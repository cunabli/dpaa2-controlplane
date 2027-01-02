//! The imperative shell: observe → reconcile → act → wait → re-observe (design D0; add-dpaa2-provisioning).
//!
//! This is the "imperative shell" wrapped around the pure core. It is generic over
//! the [`McControl`]/[`KernelControl`] trait seams so the whole convergence loop runs
//! against the in-memory fake with no board (design D10; restool-baseline). Actuation resolves the
//! DPNI index for a freshly-created port from the id the MC assigned this pass, and
//! for existing ports from the observed connection edge (design D1; restool-baseline).

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::thread::sleep;
use std::time::{Duration, Instant};

use crate::orchestration::pool::dispatch_pool_deltas;
use crate::orchestration::population::{
    dispatch_child_population, observe_link_census, plan_child_population, vfio_handoff,
};
use crate::orchestration::run::Run;
use dpaa2_api::contract::{ActError, Acting, KernelControl, McControl};
use dpaa2_api::core::error::Error;
use dpaa2_api::core::family::Family;
use dpaa2_api::core::inventory::{Ceiling, Inventory};
use dpaa2_api::core::model::{
    DesiredTopology, DpmacId, DpniId, DprcId, ObjectRef, ObservedTopology,
};
use dpaa2_api::core::types::{ConstructName, TenantName};
use dpaa2_api::families::dpdmux::DpdmuxCfg;
use dpaa2_api::families::dpio::default_dpio_cfg;
use dpaa2_api::families::dpio::derived_seats;
use dpaa2_api::families::dprc::Options;
use dpaa2_api::families::pool_lifecycle::{
    CustodyScope, ObservedPoolObject, PoolCensus, PoolDeltas, PoolFamily, PoolMembership, RawLabel,
    ShrinkBelowDraw, census_of, derived_requirement, drift_disposition, label_membership,
};
use dpaa2_api::intent::KERNEL;
use dpaa2_api::intent::compiled::{
    AttachPoint, Attributes, BindingRegime, CompiledPlan, Container, ObjectKey, PlannedObject,
    ProvenanceKey,
};
use dpaa2_api::plan::admission::{AdmissionRefusal, GrossDraw, admit};
use dpaa2_api::plan::capacity::{CapacityFace, capacity_face};
use dpaa2_api::plan::connect::{
    ChildDeferredVisibility, LinkDryRunAction, LinkEdgePlan, LinkEndState, LinkSlot, WireEnd,
    WireHeldRefusal, WirePlan, WireTransition, discharge_child, link_edge_plan, plan_wire,
};
use dpaa2_api::plan::dispatch::{Disposition, disposition};
use dpaa2_api::plan::dpdmux::{
    DemuxFace, MuxPlan, MuxRefusal, MuxStep, UPLINK_IF, observed_face_of as demux_face_of,
    plan_shared_uplink,
};
use dpaa2_api::plan::dprc::{
    Attribution, ConsumerConvergence, ContainerPlan, ContainerStep, ContainerVerdict,
    ObservedContainer, PruneBucket, PruneItem, Verb, attribute_refusal, derive_consumer_containers,
    plan_consumer_convergence, plan_prune, verdict,
};
use dpaa2_api::plan::dpsw::{
    DriftRepair, InterposeStep, Interposition, SWITCH_CREATE_CLASS, SwitchPlan, SwitchStep,
    cfg_from_attributes, observed_face_of, plan_cfg_drift, plan_interposition,
    plan_switched_domain,
};
use dpaa2_api::plan::matcher::{
    DuplicateRows, pair_fabric_dpnis, pair_link_ends, pair_singletons, pair_tenant_containers,
};
use dpaa2_api::plan::populate::ChildPlan;
use dpaa2_api::plan::reconcile::{ReconcileOptions, reconcile_with};
use dpaa2_api::plan::{Class, Plan, RebuildRefusal, Transition};

/// The root pool drift value types now live in [`dpaa2_api::plan::pool`]; re-exported so the
/// `dpaa2ctl` frontend keeps addressing them through `engine::` (bead H part 1).
pub use dpaa2_api::plan::pool::{PoolDrift, PoolFamilyDrift, PoolPass};

/// Policy for a convergence run.
#[derive(Clone, Copy, Debug)]
pub struct ConvergeConfig {
    /// Overall wall-clock budget before giving up.
    pub deadline: Duration,
    /// Delay between re-observation passes (accounts for async netdev appearance).
    pub poll_interval: Duration,
    /// Whether to tear down declared-absent ports and undeclared containers.
    /// dprc-hardening design D8 widened the intent-layer prune (D7) to
    /// containers behind `--allow disruptive` (PASS4-F5).
    pub prune: bool,
    /// The maximum disruption class the run may actuate (ADR-0015 decision 12). A
    /// plan whose headline exceeds this is refused, not applied — the default allows
    /// [`Class::Hitless`] only, and [`Class::Disruptive`] is never implied.
    pub allow: Class,
}

impl Default for ConvergeConfig {
    fn default() -> Self {
        Self {
            deadline: Duration::from_secs(30),
            poll_interval: Duration::from_millis(250),
            prune: false,
            allow: Class::Hitless,
        }
    }
}

/// The result of a convergence run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// The system reached the desired state.
    Converged,
    /// The deadline elapsed with these DPMAC anchors still unconverged.
    DeadlineExceeded {
        /// Anchors whose ports had not converged when the deadline hit.
        unconverged: Vec<DpmacId>,
    },
    /// The plan's headline disruption class exceeded the run's `--allow` gate
    /// (ADR-0015 decision 12); nothing was actuated.
    DisruptionRefused {
        /// The headline class the plan would have actuated.
        headline: Class,
        /// The maximum class the run allowed.
        allowed: Class,
    },
    /// A same-run rebuild was refused so the converge loop cannot churn a just-created
    /// port dpni into the phylink crash — the loop-breaker exit (pool-objects design D12;
    /// ADR-0008 §9). Nothing was actuated for the refused ports; each refusal's field diff
    /// pins the mispredicted projection field.
    RebuildRefused {
        /// The refused same-run rebuilds, each naming its port, dpni, and field diff.
        refusals: Vec<RebuildRefusal>,
    },
}

/// The outcome of a child-DPRC (consumer container) convergence pass — the container
/// analog of [`Outcome`] (design D2; ADR-0002; reconciler delta). Kept distinct because a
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
fn pair_containers<'a>(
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
        match dispatch_candidate_teardown(candidate, *id, mc)? {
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
fn dispatch_candidate_teardown<M: McControl>(
    candidate: &ContainerPlan,
    id: DprcId,
    mc: &M,
) -> Result<Option<Attribution>, ActError> {
    for step in &candidate.steps {
        if let Err(e) = dispatch_teardown_step(step, id, mc) {
            return match attribute_refusal(&e.cause, Options::DEFAULT, Verb::DestroyContainer) {
                Some(attribution) => Ok(Some(attribution)),
                None => Err(e),
            };
        }
    }
    Ok(None)
}

/// The outcome of the undeclared root-dpni prune pass (pool-objects design D10/D11): the root
/// analog of [`PruneOutcome`] for kernel-interface dpnis. A root dpni is a consumer (it draws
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

// ---- the switched-domain pass + the completeness guard (dpsw-typestate task 6.4; ADR-0023) ----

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

/// The outcome of the switched-domain create pass (dpsw-typestate task 6.4), mirroring
/// [`LinkOutcome`]: converged, or the whole pass refused because a create/recreate exceeds the
/// run's `--allow` gate (ADR-0015 decision 12). A teardown-verdict survivor is an
/// [`Error::Backend`], the [`prune_root_dpnis`] precedent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SwitchOutcome {
    /// Every planned root dpsw is present with a matching signature (idempotence), or was
    /// created/recreated and read back present.
    Converged,
    /// A create or recreate would actuate [`Class::Disruptive`] but the run allows less; nothing
    /// was dispatched (ADR-0015 decision 12).
    DisruptionRefused {
        /// The disruptive headline the create/recreate would actuate.
        headline: Class,
        /// The maximum class the run allowed.
        allowed: Class,
    },
}

/// What the switched-domain pass resolved for one planned dpsw (reads only), judged before the
/// gate so no verdict re-reads the board during dispatch.
pub enum SwitchVerdict {
    /// Present with a matching observable signature — nothing to do (idempotence; DPSW-I7).
    Converged,
    /// Absent — create it (create → connect edges → plug last).
    Create,
    /// Present but a create-time field drifted — destroy and recreate, never in-place
    /// (`plan_cfg_drift`; every dpsw cfg field is immutable). Carries the observed dpsw to destroy.
    Recreate {
        /// The observed dpsw the drift repair destroys before the recreate.
        destroy: ObjectRef,
    },
}

/// One planned dpsw beside its pre-dispatch verdict and that verdict's typed disruption class —
/// the headline carrier the switch gate maxes over (dpsw-hardening design D1 fold).
pub struct SwitchWork<'a> {
    /// The planned root dpsw this verdict judges (borrowed from the compiled plan).
    pub obj: &'a PlannedObject,
    /// The read-only verdict the switch pass resolved for `obj`.
    pub verdict: SwitchVerdict,
    /// `verdict`'s typed disruption class — the gate headline maxes over these.
    pub class: Class,
}

/// The root, kernel-owned dpsws a plan carries (DPSW-I6: a dpsw is kernel-ownable only, so a
/// kernel-forwarded fabric's dpsw lives in [`Container::Root`]).
fn planned_root_dpsws(plan: &CompiledPlan) -> Vec<&PlannedObject> {
    plan.objects
        .iter()
        .filter(|o| {
            matches!(o.attributes(), Attributes::Dpsw { .. }) && o.container() == &Container::Root
        })
        .collect()
}

/// The planned fabric edges of one dpsw as `(ifx, far endpoint)` pairs: each plan edge touching
/// the dpsw key on one side yields its switch-interface index and the endpoint the port faces —
/// a member dpni or the uplink dpmac (the two ADR-0022 edge rows; dpsw-typestate design D6).
fn switch_edges(plan: &CompiledPlan, dpsw: &ObjectKey) -> Vec<(u32, AttachPoint)> {
    let mut edges = Vec::new();
    for e in &plan.edges {
        match (e.a(), e.b()) {
            (AttachPoint::Object { key, port }, far) | (far, AttachPoint::Object { key, port })
                if key == dpsw =>
            {
                edges.push((*port, far.clone()));
            }
            _ => {}
        }
    }
    edges
}

/// A planner row that cannot be judged yet: it waits on a construct an earlier pass creates
/// (bead dpaa2-controlplane-eim). A plan renders it; a converge pass turns it into
/// [`Pending::interlock`], since creation precedes these passes within one run (bead
/// dpaa2-controlplane-6pd), so a pending row there is a creator bug, never a wait.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pending {
    /// The awaited construct's family: [`Family::Dprc`] for an unobserved container,
    /// [`Family::Dpni`] for an uncreated peer.
    pub family: Family,
    /// The awaited construct: a container's tenant label or a peer's construct name.
    pub waits_on: ConstructName,
    interlock: String,
}

impl Pending {
    /// The loud pass-ordering error a converge pass raises for this row.
    #[must_use]
    pub fn interlock(self) -> Error {
        Error::Backend(self.interlock)
    }
}

/// The [`Pending`] verdict for a row whose container is not observed yet, waiting on the
/// container's tenant (root, always observed, names the kernel).
fn container_pending(container: &Container, interlock: String) -> Pending {
    let waits_on = match container {
        Container::Root => ConstructName::from(KERNEL),
        Container::Child(tenant) => ConstructName::from(tenant),
    };
    Pending {
        family: Family::Dprc,
        waits_on,
        interlock,
    }
}

/// The refusal for a dprc, dpsw, or dpdmux label the board carries on two or more rows
/// (design D4; matcher-unification): the match names the rows and the pass acts on none of
/// them, so the operator resolves what the board cannot disambiguate.
fn ambiguity_refusal(refusals: DuplicateRows) -> Error {
    let named: Vec<String> = refusals
        .into_iter()
        .map(|(a, rows)| {
            let container = match &a.container {
                Container::Root => KERNEL.to_owned(),
                Container::Child(tenant) => tenant.to_string(),
            };
            let label = a.label.as_ref().map_or("", ConstructName::as_str);
            let rows: Vec<String> = rows.iter().map(ToString::to_string).collect();
            format!(
                "{} `{label}` in `{container}` is carried by rows {}",
                a.family,
                rows.join(", ")
            )
        })
        .collect();
    Error::Config(format!(
        "ambiguous board rows, resolve the duplicate: {}",
        named.join("; ")
    ))
}

/// Resolves one planned switch-edge endpoint to the MC [`ObjectRef`] a `connect_switch_port`
/// peer renders (dpsw-typestate task 6.4): a bare dpmac is addressed directly; a member dpni is
/// resolved to the row the pass's one fabric pairing gave it (design D5; matcher-unification) —
/// the dpni the population/link passes already created by the time this runs. A dpni that cannot
/// be resolved yet is the typed [`Pending`] row (bead dpaa2-controlplane-eim), never a
/// silently-skipped edge.
fn resolve_switch_peer<M: McControl>(
    plan: &CompiledPlan,
    cache: &LinkPoolCache<'_, M>,
    children: &BTreeMap<ConstructName, DprcId>,
    endpoint: &AttachPoint,
) -> Result<Result<ObjectRef, Pending>, Error> {
    let key = match endpoint {
        AttachPoint::Mac(dpmac) => {
            return Ok(Ok(ObjectRef::new(Family::Dpmac, dpmac.into_inner())));
        }
        AttachPoint::Object { key, .. } => key,
    };
    if key.family != Family::Dpni {
        return Err(Error::Backend(format!(
            "planned peer {key} is neither a dpmac nor a dpni"
        )));
    }
    let member = plan
        .objects
        .iter()
        .find(|o| o.key() == key)
        .ok_or_else(|| Error::Backend(format!("planned peer {key} is not in the plan")))?;
    if link_container_id(cache.root, member.container(), children).is_none() {
        let interlock = format!("planned peer {key}'s container is not observed yet");
        return Ok(Err(container_pending(member.container(), interlock)));
    }
    Ok(match cache.fabric_dpnis(plan, children)?.get(key) {
        Some(&row) => Ok(row),
        None => Err(Pending {
            family: Family::Dpni,
            waits_on: member.label().clone(),
            interlock: format!(
                "planned peer `{}` ({key}) is not yet created in its container",
                member.label()
            ),
        }),
    })
}

/// The dpni currently facing `dpmac`, looked up across both regimes: a root dpni through the
/// observed topology's `connected_to` edge, then — the V-DPSW-5 witness shape — a child dpni by
/// sweeping each observed child container's dpni pool rows and (dpsw-typestate design D10)
/// asking `dprc_get_connection` whether it faces the uplink dpmac. The sweep is bounded to the
/// containers the observation already enumerates (no new verb, no bus rescan). `None` when the
/// dpmac is free — a fresh switched-domain create with no flat edge to sever.
fn dpni_facing_uplink<M: McControl>(mc: &M, dpmac: DpmacId) -> Result<Option<DpniId>, Error> {
    if let Some(dpni) = mc
        .observe()?
        .dpnis
        .iter()
        .find(|d| d.connected_to == Some(dpmac))
        .map(|d| d.id)
    {
        return Ok(Some(dpni));
    }
    let uplink = ObjectRef::new(Family::Dpmac, dpmac.into_inner());
    for &id in mc.observe_containers()?.keys() {
        for row in mc.observe_pool(Some(id), Family::Dpni)? {
            let dpni = DpniId::new(row.object.ordinal());
            if mc.dprc_get_connection(dpni)? == Some(uplink) {
                return Ok(Some(dpni));
            }
        }
    }
    Ok(None)
}

/// Dispatches one dpsw create by executing [`plan_switched_domain`]'s typed [`SwitchStep`]
/// sequence (dpsw-hardening design D1 fold): resolve each planned edge to its MC peer (reads
/// only), plan the create, then — the flat-to-switched sever FIRST when the uplink dpmac already
/// faces a dpni (the typed severed-witness path, `plan_interposition`) — run the plan's create →
/// connect-each-port → plug-last moves. The connects go through the interface-indexed
/// `connect_switch_port` (ADR-0022); the plug is `dprc_assign(..., Some(true))` on the dpsw object
/// (DPSW-I9's recipe tail). A member port beyond the created `num_ifs` is the plan's
/// [`SwitchPlan::PortOverflow`] refusal, surfaced as [`Error::SwitchPortOverflow`] before any mutation
/// (DPSW-I10).
fn dispatch_switch_create<M: McControl, K>(
    plan: &CompiledPlan,
    run: &Run<M, K>,
    cache: &LinkPoolCache<'_, M>,
    children: &BTreeMap<ConstructName, DprcId>,
    obj: &PlannedObject,
) -> Result<(), ActError> {
    let mc = &Acting::new(run.mc());
    let edges = switch_edges(plan, obj.key());
    let mut ports = Vec::with_capacity(edges.len());
    for (ifx, endpoint) in &edges {
        let peer =
            resolve_switch_peer(plan, cache, children, endpoint)?.map_err(Pending::interlock)?;
        ports.push((*ifx, peer));
    }
    let steps = match plan_switched_domain(obj.label().clone(), obj.attributes(), &ports)? {
        SwitchPlan::Create(steps) => steps,
        SwitchPlan::PortOverflow(overflow) => {
            return Err(Error::SwitchPortOverflow(overflow).into());
        }
    };

    // Interposition (dpsw-typestate design D10): the planned uplink dpmac and the member ifx name
    // the rewire. When that dpmac currently faces a dpni, the dpni–dpmac edge is severed first
    // through the typed `SeveredProof` path, so no step strands the port driverless (ADR-0008 §8).
    let uplink = edges.iter().find_map(|(ifx, far)| match far {
        AttachPoint::Mac(dpmac) => Some((*ifx, *dpmac)),
        AttachPoint::Object { .. } => None,
    });
    let member_ifx = edges.iter().find_map(|(ifx, far)| match far {
        AttachPoint::Object { key, .. } if key.family == Family::Dpni => Some(*ifx),
        _ => None,
    });
    if let (Some((uplink_ifx, dpmac)), Some(member_ifx)) = (uplink, member_ifx)
        && let Some(facing) = dpni_facing_uplink(mc, dpmac)?
    {
        let Interposition {
            steps: interpose,
            proof: _severed,
        } = plan_interposition(facing, dpmac, uplink_ifx, member_ifx);
        for step in &interpose {
            match step {
                InterposeStep::Sever(Transition::Disconnect { dpni }) => {
                    mc.dprc_disconnect(run.root(), *dpni)?;
                }
                // ConnectUplink/ConnectMember name the edges the plan's ConnectPort steps already carry in order — honored there, not re-dispatched (dpsw-hardening design D1 fold).
                InterposeStep::Sever(_)
                | InterposeStep::ConnectUplink { .. }
                | InterposeStep::ConnectMember { .. } => {}
            }
        }
    }

    let mut created: Option<ObjectRef> = None;
    for step in steps {
        match step {
            SwitchStep::CreateSwitch { label, cfg } => {
                created = Some(run.create_dpsw_in(None, &cfg, &label)?);
            }
            SwitchStep::ConnectPort { ifx, endpoint } => {
                let dpsw =
                    created.expect("plan_switched_domain emits CreateSwitch before ConnectPort");
                mc.connect_switch_port(run.root(), dpsw, ifx, endpoint)?;
            }
            SwitchStep::PlugSwitch => {
                let dpsw =
                    created.expect("plan_switched_domain emits CreateSwitch before PlugSwitch");
                mc.dprc_assign(run.root(), dpsw, None, Some(true))?;
            }
        }
    }
    if let Some(dpsw) = created {
        tracing::info!(label = %obj.label(), %dpsw, "created and plugged switched domain");
    }
    Ok(())
}

/// Plans every planned root dpsw read-only — the exact verdict set [`converge_switches`] judges,
/// rendered by `intent plan` without dispatching (dpsw-hardening task 5.1). Presence is observed by
/// label (a root dpsw pool row bearing the construct name), each verdict's typed class carried
/// alongside it. An empty plan reads no pool, preserving the convergence pass's early return.
/// Shares this resolution and `plan_cfg_drift` authority with the convergence, so the predicted
/// transition is the one `intent apply` actuates (review finding M4).
///
/// # Errors
/// Propagates a backend read failure.
pub fn plan_switches<'a, M: McControl, K>(
    plan: &'a CompiledPlan,
    run: &Run<M, K>,
) -> Result<Vec<SwitchWork<'a>>, Error> {
    let mc = run.mc();
    let dpsws = planned_root_dpsws(plan);
    if dpsws.is_empty() {
        return Ok(Vec::new());
    }

    // Resolve each dpsw's desired cfg and verdict (reads only), so the gate is judged before any
    // mutation (the converge_links shape). Presence is observed by label — a root dpsw pool row
    // bearing the construct name.
    let observed = mc.observe_pool(None, Family::Dpsw)?;
    let labels: Vec<&ConstructName> = dpsws.iter().map(|o| o.label()).collect();
    let present = pair_singletons(Family::Dpsw, &Container::Root, &labels, &observed)
        .map_err(ambiguity_refusal)?;
    let mut work = Vec::new();
    for obj in dpsws {
        let desired = cfg_from_attributes(obj.attributes())?;
        let (verdict, class) = match present.get(obj.label()) {
            None => (SwitchVerdict::Create, SWITCH_CREATE_CLASS),
            Some(&row) => {
                let face = observed_face_of(&mc.observe_dpsw(run.root(), row)?);
                let repair = plan_cfg_drift(&desired, row, &face);
                let verdict = match &repair {
                    DriftRepair::Converged => SwitchVerdict::Converged,
                    DriftRepair::Recreate { destroy } => {
                        SwitchVerdict::Recreate { destroy: *destroy }
                    }
                };
                (verdict, repair.class())
            }
        };
        work.push(SwitchWork {
            obj,
            verdict,
            class,
        });
    }
    Ok(work)
}

/// Converges every planned root dpsw after the link pass (dpsw-typestate task 6.4; design D6):
/// resolve each by its construct label (the status.rs discovery seam's approach), judge the
/// verdict by re-observation only (DPSW-I7; exit codes never judge), gate any create/recreate
/// against `cfg.allow` before any dispatch, then create (or destroy-and-recreate on cfg drift)
/// in the baseline recipe order. A present dpsw whose observable signature matches is converged
/// and dispatches nothing (idempotence); a cfg drift is `unbind_current` → `destroy_dpsw` →
/// re-observe-absent (the typed `destroy_dpsw` contract) → create (`plan_cfg_drift`; every dpsw
/// cfg field is immutable). Each work item's class comes from its typed carrier
/// ([`SWITCH_CREATE_CLASS`] for a create, [`DriftRepair::class`] for a drift repair), so the gate
/// headline is their max and never a literal (dpsw-hardening design D1 fold).
///
/// The verdict set comes from [`plan_switches`] — one authority, so `intent plan` previews exactly the
/// verdicts this pass judges and the preview never disagrees with the convergence (review finding
/// M4; dpsw-hardening task 5.1).
///
/// # Errors
/// Propagates a backend/kernel read/dispatch error; `create_dpsw_in` and `destroy_dpsw` carry
/// the re-observation verdict, so a surviving object after a success-reported destroy surfaces as
/// their [`Error::Backend`].
pub fn converge_switches<M: McControl, K: KernelControl>(
    plan: &CompiledPlan,
    run: &Run<M, K>,
    cfg: ConvergeConfig,
) -> Result<SwitchOutcome, ActError> {
    let mc = &Acting::new(run.mc());
    let kernel = &Acting::new(run.kernel());
    let work = plan_switches(plan, run)?;
    if work.is_empty() {
        return Ok(SwitchOutcome::Converged);
    }

    // Headline = max over the work items' typed class carriers; gate before any dispatch, no literal (dpsw-hardening design D1 fold; ADR-0015 decision 12).
    let headline = work.iter().map(|w| w.class).max().unwrap_or_default();
    if headline == Class::Hitless {
        return Ok(SwitchOutcome::Converged);
    }
    if headline > cfg.allow {
        tracing::debug!(allowed = %cfg.allow, "switched-domain convergence exceeds allowed disruption class");
        return Ok(SwitchOutcome::DisruptionRefused {
            headline,
            allowed: cfg.allow,
        });
    }

    let children = children_of(plan, &mc.observe_containers()?)?;
    let cache = LinkPoolCache::new(run);
    for w in work {
        match w.verdict {
            SwitchVerdict::Converged => {}
            SwitchVerdict::Create => {
                dispatch_switch_create(plan, run, &cache, &children, w.obj)?;
            }
            SwitchVerdict::Recreate { destroy } => {
                // Drift is a destroy-and-recreate: unbind the kernel face, destroy (the verb
                // re-observes absence), then recreate (ADR-0008 §8; `docs/baseline/dpsw.md`).
                kernel.unbind_current(&destroy)?;
                mc.destroy_dpsw(None, &destroy)?;
                dispatch_switch_create(plan, run, &cache, &children, w.obj)?;
            }
        }
    }
    Ok(SwitchOutcome::Converged)
}

// ---- the shared-uplink pass (dpdmux-typestate task 4.2) ----

/// The outcome of the shared-uplink pass (dpdmux-typestate task 4.2), the [`SwitchOutcome`]
/// sibling: converged, gate-refused, refused typed by the plan, or judged nothing for a demux
/// whose read-back is unobservable.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DemuxOutcome {
    /// Every planned demux matches its read-back, or its steps were dispatched.
    Converged,
    /// A step would actuate above the run's `--allow` gate; nothing was dispatched (ADR-0015 decision 12).
    DisruptionRefused {
        /// The headline the steps would actuate.
        headline: Class,
        /// The maximum class the run allowed.
        allowed: Class,
    },
    /// The plan refused a demux before any step; nothing was dispatched. Drift refuses, never
    /// repairs (DPDMUX-I4).
    Refused {
        /// The shared uplink's construct name.
        label: ConstructName,
        /// The plan's typed refusal.
        refusal: MuxRefusal,
    },
    /// These demuxes read back unobservable, so this run judged them nothing: no step, no
    /// refusal (dpseci-typestate design D9). Every judgeable demux was still dispatched.
    Unobservable {
        /// The unjudged shared uplinks' construct names.
        labels: Vec<ConstructName>,
    },
}

/// What the shared-uplink pass resolved for one planned demux (reads only).
pub enum DemuxVerdict {
    /// The read-back was judged: the typed plan, beside the present demux the connects address.
    Judged {
        /// The observed demux, `None` when absent (a `CreateDemux` step then mints it).
        present: Option<ObjectRef>,
        /// The plan's verdict.
        plan: MuxPlan,
    },
    /// Present but unobservable — judges nothing this run, never read as absent.
    Unobservable,
    /// Its container or a consumer dpni is not resolvable yet; a plan previews the wait and
    /// a converge pass refuses it loud (bead dpaa2-controlplane-eim).
    Pending(Pending),
}

/// One planned demux beside its verdict and the max class of its steps — the headline carrier
/// the demux gate maxes over (dpsw-hardening design D1 fold).
pub struct DemuxWork<'a> {
    /// The planned demux (borrowed from the compiled plan).
    pub obj: &'a PlannedObject,
    /// The read-only verdict the pass resolved for `obj`.
    pub verdict: DemuxVerdict,
    /// The max [`MuxStep::class`] over the verdict's steps; hitless when there are none.
    pub class: Class,
}

/// The root-resident dpnis every planned demux or dpsw faces: each dpni a dpdmux downlink or
/// dpsw member edge faces ([`switch_edges`], the edge set [`plan_demuxes`] and
/// [`resolve_switch_peer`] resolve) that the plan places in [`Container::Root`] — a kernel
/// consumer's downlink or a kernel fabric member's host port, which no port edge or link end
/// carries, so [`converge_links`] creates it before the demux and switch passes connect it
/// (dpdmux-typestate design D9; bead dpaa2-controlplane-6pd).
fn root_fabric_dpnis(plan: &CompiledPlan) -> Vec<&PlannedObject> {
    fabric_dpnis(plan)
        .into_iter()
        .filter(|o| o.container() == &Container::Root)
        .collect()
}

/// Every dpni a planned demux or dpsw faces, in any container — the ends
/// [`LinkPoolCache::fabric_dpnis`] pairs.
fn fabric_dpnis(plan: &CompiledPlan) -> Vec<&PlannedObject> {
    let mut consumers = Vec::new();
    for mux in plan.objects.iter().filter(|o| {
        matches!(
            o.attributes(),
            Attributes::Dpdmux { .. } | Attributes::Dpsw { .. }
        )
    }) {
        for (_, far) in switch_edges(plan, mux.key()) {
            if let AttachPoint::Object { key, .. } = far
                && let Some(obj) = plan.objects.iter().find(|o| o.key() == &key)
                && matches!(obj.attributes(), Attributes::Dpni { .. })
            {
                consumers.push(obj);
            }
        }
    }
    consumers
}

/// Plans every planned demux read-only — the one verdict authority [`converge_demuxes`] judges
/// and a plan reuses. Each demux sits in its steering tenant's container; presence is the
/// pool row bearing its construct label, the face is [`observed_face_of`](dpaa2_api::plan::dpdmux::observed_face_of),
/// and [`plan_shared_uplink`] carries the whole verdict — this shell restates no recipe order.
///
/// # Errors
/// Propagates a backend read failure; a demux container or consumer dpni not yet present is a
/// [`DemuxVerdict::Pending`] row, never an error (bead dpaa2-controlplane-eim).
pub fn plan_demuxes<'a, M: McControl, K>(
    plan: &'a CompiledPlan,
    run: &Run<M, K>,
) -> Result<Vec<DemuxWork<'a>>, Error> {
    let mc = run.mc();
    let demuxes: Vec<(&PlannedObject, &DpdmuxCfg)> = plan
        .objects
        .iter()
        .filter_map(|o| match o.attributes() {
            Attributes::Dpdmux { cfg } => Some((o, cfg)),
            _ => None,
        })
        .collect();
    if demuxes.is_empty() {
        return Ok(Vec::new());
    }

    let root = run.root();
    let children = children_of(plan, &mc.observe_containers()?)?;
    let declared = root_declared(plan);
    let cache = LinkPoolCache::new(run);
    let mut work = Vec::new();
    for (obj, cfg) in demuxes {
        let pending = |p| DemuxWork {
            obj,
            verdict: DemuxVerdict::Pending(p),
            class: Class::default(),
        };
        let Some(container) = link_container_id(root, obj.container(), &children) else {
            let interlock = format!(
                "shared uplink `{}`'s container is not observed yet",
                obj.label()
            );
            work.push(pending(container_pending(obj.container(), interlock)));
            continue;
        };
        let scope = link_observe_scope(root, container);
        // Uplink is interface 0, downlinks 1 and above (DPDMUX-I8); the plan judges legality.
        let mut edges = Vec::new();
        let mut waits = None;
        for (ifx, endpoint) in switch_edges(plan, obj.key()) {
            match resolve_switch_peer(plan, &cache, &children, &endpoint)? {
                Ok(peer) => edges.push((ifx, peer)),
                Err(p) => {
                    waits = Some(p);
                    break;
                }
            }
        }
        if let Some(p) = waits {
            work.push(pending(p));
            continue;
        }
        // The companion dpmcp rides the container's census; its derived draw already counts the demux's (DPDMUX-I6).
        // Admission prices that same derived draw, so this count and the dpmcp row agree (capacity-census delta, DPDMUX-I5).
        let companion_present = census_of(&mc.observe_pool(scope, Family::Dpmcp)?, &declared)
            .managed()
            >= derived_requirement(plan, obj.container(), PoolFamily::Dpmcp);
        let rows = mc.observe_pool(scope, Family::Dpdmux)?;
        let row = pair_singletons(Family::Dpdmux, obj.container(), &[obj.label()], &rows)
            .map_err(ambiguity_refusal)?
            .remove(obj.label());
        let verdict = match row {
            None => DemuxVerdict::Judged {
                present: None,
                plan: plan_shared_uplink(
                    obj.label(),
                    container,
                    cfg,
                    &edges,
                    companion_present,
                    None,
                ),
            },
            Some(row) => match demux_face_of(&mc.observe_dpdmux(container, row)?) {
                DemuxFace::Observed(observed) => DemuxVerdict::Judged {
                    present: Some(row),
                    plan: plan_shared_uplink(
                        obj.label(),
                        container,
                        cfg,
                        &edges,
                        companion_present,
                        Some(&observed),
                    ),
                },
                // Unobservable is never absent: judging it as `None` would plan a second create (dpseci-typestate design D9).
                DemuxFace::Unobservable => DemuxVerdict::Unobservable,
            },
        };
        let class = match &verdict {
            DemuxVerdict::Judged {
                plan: MuxPlan::Steps(steps),
                ..
            } => steps.iter().map(MuxStep::class).max().unwrap_or_default(),
            _ => Class::default(),
        };
        work.push(DemuxWork {
            obj,
            verdict,
            class,
        });
    }
    Ok(work)
}

/// Dispatches one demux's planned steps in the plan's order: the companion through the dpmcp
/// pool verb, the create into the steering tenant's container, each connect at the common
/// ancestor, an endpoint teardown through the dpni unbind → destroy path (ADR-0008 §8), and the
/// plug as `dprc_assign(..., Some(true))` on the demux, the `PlugSwitch` dispatch (DPRC-I2).
fn dispatch_demux_steps<M: McControl, K: KernelControl>(
    run: &Run<M, K>,
    obj: &PlannedObject,
    present: Option<ObjectRef>,
    steps: Vec<MuxStep>,
) -> Result<(), ActError> {
    let mc = &Acting::new(run.mc());
    let kernel = &Acting::new(run.kernel());
    let root = run.root();
    let mut demux = present;
    for step in steps {
        match step {
            MuxStep::CreateCompanion { container } => {
                run.dpmcp_create(link_observe_scope(root, container), obj.label())?;
            }
            MuxStep::CreateDemux {
                container,
                label,
                cfg,
            } => {
                demux = Some(run.create_dpdmux_in(Some(container), &cfg, &label)?);
            }
            MuxStep::ConnectUplink { dpmac } => {
                let mux = demux.expect("a connect follows CreateDemux or a present demux");
                mc.connect_demux_port(root, mux, UPLINK_IF, dpmac)?;
            }
            MuxStep::ConnectDownlink { ifx, dpni } => {
                let mux = demux.expect("a connect follows CreateDemux or a present demux");
                mc.connect_demux_port(root, mux, ifx, dpni)?;
            }
            MuxStep::DestroyEndpoint { object } => {
                // The downlink's only teardown is the endpoint's destroy (dpdmux-typestate design D3).
                let dpni = DpniId::new(object.ordinal());
                kernel.unbind(dpni)?;
                mc.destroy(dpni)?;
            }
            MuxStep::PlugDemux { container } => {
                let mux = demux.expect("the plug follows CreateDemux or a present demux");
                mc.dprc_assign(container, mux, None, Some(true))?;
            }
        }
    }
    if let Some(mux) = demux {
        tracing::info!(label = %obj.label(), %mux, "converged shared uplink");
    }
    Ok(())
}

/// Converges every planned demux after the switched domains (dpdmux-typestate task 4.2): judge
/// every verdict through [`plan_demuxes`] first, refuse typed before any dispatch, gate the
/// headline (the max step class, never a literal; dpsw-hardening design D1 fold) against
/// `cfg.allow`, then dispatch each demux's steps. An unobservable demux is skipped and named.
///
/// # Errors
/// Propagates a backend/kernel read or dispatch error; a [`DemuxVerdict::Pending`] row is its
/// [`Pending::interlock`] error.
pub fn converge_demuxes<M: McControl, K: KernelControl>(
    plan: &CompiledPlan,
    run: &Run<M, K>,
    cfg: ConvergeConfig,
) -> Result<DemuxOutcome, ActError> {
    let work = plan_demuxes(plan, run)?;
    // Creation precedes this pass, so a pending row is a creator bug: fail loud (bead dpaa2-controlplane-eim).
    if let Some(p) = work.iter().find_map(|w| match &w.verdict {
        DemuxVerdict::Pending(p) => Some(p.clone()),
        _ => None,
    }) {
        return Err(p.interlock().into());
    }
    for w in &work {
        if let DemuxVerdict::Judged {
            plan: MuxPlan::Refused(refusal),
            ..
        } = &w.verdict
        {
            return Ok(DemuxOutcome::Refused {
                label: w.obj.label().clone(),
                refusal: *refusal,
            });
        }
    }
    let headline = work.iter().map(|w| w.class).max().unwrap_or_default();
    if headline > cfg.allow {
        tracing::debug!(allowed = %cfg.allow, "shared-uplink convergence exceeds allowed disruption class");
        return Ok(DemuxOutcome::DisruptionRefused {
            headline,
            allowed: cfg.allow,
        });
    }

    let mut unobservable = Vec::new();
    for w in work {
        match w.verdict {
            DemuxVerdict::Judged {
                present,
                plan: MuxPlan::Steps(steps),
            } => dispatch_demux_steps(run, w.obj, present, steps)?,
            DemuxVerdict::Judged { .. } | DemuxVerdict::Pending(_) => {}
            DemuxVerdict::Unobservable => unobservable.push(w.obj.label().clone()),
        }
    }
    if unobservable.is_empty() {
        Ok(DemuxOutcome::Converged)
    } else {
        Ok(DemuxOutcome::Unobservable {
            labels: unobservable,
        })
    }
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

/// Dispatches one prune-teardown step against the target container `id`. A [`Destroy`]
/// maps to `dprc_destroy(id)`; an [`UnplugResident`] maps to `assign --plugged=0` on its
/// family-qualified [`ObjectRef`] — the operand the observation now carries, so the F-ebusy
/// unplug is dispatchable rather than a deferred read-back (review M1; PASS3-F3/F14).
///
/// [`Destroy`]: ContainerStep::Destroy
/// [`UnplugResident`]: ContainerStep::UnplugResident
fn dispatch_teardown_step<M: McControl>(
    step: &ContainerStep,
    id: DprcId,
    mc: &M,
) -> Result<(), ActError> {
    let mc = &Acting::new(mc);
    match step {
        ContainerStep::Destroy => {
            mc.dprc_destroy(id)?;
            tracing::info!(%id, "destroyed undeclared child dprc container");
            Ok(())
        }
        ContainerStep::UnplugResident { object } => {
            mc.dprc_assign(id, *object, None, Some(false))?;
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
    let mc = &Acting::new(run.mc());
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
            let id = mc.dprc_create(parent, *options, label)?;
            tracing::info!(%id, %label, "created child dprc container");
            Ok(Some(id))
        }
        other => Err(Error::Backend(format!(
            "container-only convergence emits no {other:?} (companion sets ride converge_pools, child dpnis ride converge_population)"
        )).into()),
    }
}

/// The pool families a root convergence pass visits, in dependency order
/// (dpmcp→dpbp→dpcon; everything draws a dpmcp — pool-objects design D8). dpio is a seat,
/// converged after the trio (pool-objects design D4), so it is not in this array.
const POOL_TRIO: [PoolFamily; 3] = [PoolFamily::Dpmcp, PoolFamily::Dpbp, PoolFamily::Dpcon];

/// The outcome of the root-scope pool convergence pass (pool-objects task 3.4) — the pool
/// analog of [`ContainerOutcome`]. Kept distinct because a pool refusal is a typed
/// [`ShrinkBelowDraw`] (pool-objects design D3), not a container [`Attribution`] nor a DPMAC deadline.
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

/// The declared-name recognition set the root census and dispatch judge custody against —
/// every planned object's label (companions wear their consumer's name, ADR-0015). The same
/// label-fingerprint declaredness the inventory and the `plan::dprc` prune use (ADR-0010 §4
/// refined by ADR-0015), so a reconciler-grown companion reads back managed.
fn root_declared(plan: &CompiledPlan) -> BTreeSet<ConstructName> {
    plan.objects.iter().map(|o| o.label().clone()).collect()
}

/// The label a root grow of `family` stamps — the label of a planned root object of that
/// family (companions wear their consumer's name, ADR-0015; at root that is the kernel or a
/// restricted drawer pooling it). Anonymity is the pattern's truth (pool-objects design D2), so the pick
/// is not a policy surface as long as it is a declared name — the census recognizes any
/// declared name as managed. A grow only fires when the requirement is positive, so a
/// planned object always exists then; the [`KERNEL`] fallback covers the grow-free case
/// (destroy/prune ignore the label), root being the kernel's own container.
fn root_family_label(plan: &CompiledPlan, family: Family) -> ConstructName {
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
fn plan_pools_with_inventory<M: McControl>(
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

/// The pending demux creates admission prices on the MC-global bp row (V-DPDMUX-3 rev 1): a
/// read-only estimate, never the verdict — [`plan_demuxes`] stays the one verdict authority with
/// peers. Check-without-reservation tolerates it (ADR-0023 design D9): a stale guard costs one
/// refused verb, the firmware re-validates at dispatch. A planned demux counts as pending when its
/// container is unobserved, or its container's census holds no row wearing its construct label.
fn pending_demux_creates<M: McControl, K>(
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

/// Derives the capacity face from the same root observations [`plan_pools`] folds — the trio
/// [`census_of`] rows and the dpio seat count — plus the one dpsw FDB budget the inventory
/// carries (the `Dpsw` ceiling as the V-DPSW-2 bracket, one draw unit per observed dpsw label),
/// then judges the plan's pending draw against it (ADR-0023 design D5/D8). The pending draw is
/// the creates this run's passes would dispatch, read from the convergence judgments already in
/// hand — never a second judgment: the trio grow/create count ([`PoolDeltas::create`] from
/// [`plan_pools`]), the dpio seat deficit, and each create/recreate switch verdict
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

/// Converges the root's pool families toward the compiled plan's derived counts (pool-objects
/// task 3.4; pool-objects design D3), mirroring [`dispatch_child_population`] at root scope:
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

/// The outcome of the child-population pass (pool-objects design D11) — the population analog
/// of [`ContainerOutcome`]. Kept distinct because a population refusal is either the disruption
/// gate or the bound-child drift refusal (ADR-0017), neither a container [`Attribution`] nor a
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
    /// root [`PoolOutcome::ShrinkRefused`] (ADR-0020 decision 3; pool-objects design D10).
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

/// The outcome of the root-reconcile link pass (cross-dprc-links task 5.2 Half B) — the
/// dpni↔dpni analog of [`PopulationOutcome`]. Distinct because a link refusal is either the
/// disruption gate or the typed held-end (disconnect-before-reconnect) refusal, neither of which
/// the population outcomes carry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LinkOutcome {
    /// Every declared dpni↔dpni link is wired to its planned peer (or waiting on a pending end a
    /// later level-triggered pass resolves); the idempotence witness reproduces it.
    Converged,
    /// A link's headline exceeded the run's `--allow` gate (ADR-0015 decision 12); nothing was
    /// actuated. A root-end create or a fresh connect is [`Class::Disruptive`].
    DisruptionRefused {
        /// The headline the pass would have actuated.
        headline: Class,
        /// The maximum class the run allowed.
        allowed: Class,
    },
    /// One or more link ends are held by a peer other than the plan names (DPRC-I5
    /// disconnect-before-reconnect); the pass refuses rather than silently rewire, and nothing is
    /// actuated (cross-dprc-links design D7).
    RewireRefused {
        /// The held-end refusals, each naming the end, its observed peer, and the planned peer.
        refusals: Vec<WireHeldRefusal>,
    },
}

/// The distinct child (non-root) containers the compiled plan places objects in, by tenant
/// name (pool-objects design D11). A child that owns a container appears here; the root and a
/// restricted drawer pooling the kernel do not.
fn child_tenants(plan: &CompiledPlan) -> BTreeSet<TenantName> {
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
/// exists, and the level-triggered re-run populates it once [`converge_containers`] has.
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
/// (pool-objects D11; system-integration req 1), run after [`converge_containers`] so each
/// child exists before it is populated. Mirrors [`converge_pools`] at child scope: plan → gate →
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

/// Each planned tenant's observed container id, the one verdict every pass resolves a
/// tenant through (design D5; matcher-unification; row 14); a duplicate label refuses.
fn children_of(
    plan: &CompiledPlan,
    observed: &BTreeMap<DprcId, ObservedContainer>,
) -> Result<BTreeMap<ConstructName, DprcId>, Error> {
    pair_tenant_containers(plan, observed).map_err(ambiguity_refusal)
}

/// The MC container id a planned [`Container`] resolves to, or `None` when a child container is
/// not yet observed (cross-dprc-links design D2): the root is `root`, the run's root; a child is
/// read from the observed label→id map `plan_population` also builds.
fn link_container_id(
    root: DprcId,
    container: &Container,
    children: &BTreeMap<ConstructName, DprcId>,
) -> Option<DprcId> {
    match container {
        Container::Root => Some(root),
        Container::Child(tenant) => children.get(&ConstructName::from(tenant)).copied(),
    }
}

/// The `observe_pool` scope for a container id — `None` for `root`, the run's root (the
/// sentinel), `Some(id)` for a child, matching the child-population resolution
/// (pool-objects design D11).
fn link_observe_scope(root: DprcId, id: DprcId) -> Option<DprcId> {
    (id != root).then_some(id)
}

/// A per-pass dpni pool-row cache for the link pass (link-hardening task 5.1, S27): each
/// container's `observe_pool(scope, Dpni)` rows are read ONCE per pass, so the N link edges resolve
/// (and the root ends plug) against one read per container instead of one per edge — the same
/// per-apply rescan prune the [`McControl::observe_container`] doc records. A create invalidates
/// the mutated container's entry, so a later edge re-reads it; the cache lives in the shell, never
/// as interior mutability behind the trait (the per-MC-command seam #10 drops into, cross-dprc-links design D6).
struct LinkPoolCache<'m, M: McControl> {
    mc: &'m M,
    root: DprcId,
    rows: RefCell<BTreeMap<Option<DprcId>, Vec<ObservedPoolObject>>>,
    ends: RefCell<Option<BTreeMap<ObjectKey, ObjectRef>>>,
    fabric: RefCell<Option<BTreeMap<ObjectKey, ObjectRef>>>,
}

impl<'m, M: McControl> LinkPoolCache<'m, M> {
    fn new<K>(run: &'m Run<M, K>) -> Self {
        Self {
            mc: run.mc(),
            root: run.root(),
            rows: RefCell::new(BTreeMap::new()),
            ends: RefCell::new(None),
            fabric: RefCell::new(None),
        }
    }

    /// Every fabric-facing dpni's observed row, resolved once per pass through
    /// [`pair_fabric_dpnis`] so the switch and demux edges share one injective pairing
    /// (design D5; matcher-unification).
    fn fabric_dpnis(
        &self,
        plan: &CompiledPlan,
        children: &BTreeMap<ConstructName, DprcId>,
    ) -> Result<BTreeMap<ObjectKey, ObjectRef>, Error> {
        if let Some(fabric) = self.fabric.borrow().as_ref() {
            return Ok(fabric.clone());
        }
        let root = self.root;
        let ends = fabric_dpnis(plan);
        let mut rows = BTreeMap::new();
        for end in &ends {
            if let Some(id) = link_container_id(root, end.container(), children)
                && !rows.contains_key(end.container())
            {
                rows.insert(
                    end.container().clone(),
                    self.dpni_rows(link_observe_scope(root, id))?,
                );
            }
        }
        let fabric = pair_fabric_dpnis(&ends, &rows);
        *self.fabric.borrow_mut() = Some(fabric.clone());
        Ok(fabric)
    }

    /// Every planned link end's observed row, resolved once per pass through [`pair_link_ends`] so
    /// the edges share one injective pairing (design D5; matcher-unification).
    fn link_ends(
        &self,
        plan: &CompiledPlan,
        children: &BTreeMap<ConstructName, DprcId>,
    ) -> Result<BTreeMap<ObjectKey, ObjectRef>, Error> {
        if let Some(ends) = self.ends.borrow().as_ref() {
            return Ok(ends.clone());
        }
        let census = observe_link_census(self.mc, plan, children, |scope| self.dpni_rows(scope))?;
        let ends = pair_link_ends(plan, &census);
        *self.ends.borrow_mut() = Some(ends.clone());
        Ok(ends)
    }

    /// The dpni pool rows for `scope`, observed once then served from the cache for the rest of the
    /// pass (one restool spawn per container per pass).
    fn dpni_rows(&self, scope: Option<DprcId>) -> Result<Vec<ObservedPoolObject>, Error> {
        if let Some(rows) = self.rows.borrow().get(&scope) {
            return Ok(rows.clone());
        }
        let rows = self.mc.observe_pool(scope, Family::Dpni)?;
        self.rows.borrow_mut().insert(scope, rows.clone());
        Ok(rows)
    }

    /// Drops `scope`'s cached rows after a create in it, so the next read re-observes (step 4): a
    /// freshly minted end would otherwise be absent from a later edge's resolution.
    fn invalidate(&self, scope: Option<DprcId>) {
        self.rows.borrow_mut().remove(&scope);
        self.ends.borrow_mut().take();
        self.fabric.borrow_mut().take();
    }
}

/// Resolves one dpni↔dpni edge's two ends from the compiled plan and the board
/// (cross-dprc-links design D2): looks up both planned ends, takes the rows the pass's one
/// [`pair_link_ends`] pairing gave them (design D5; matcher-unification), and hands them to
/// [`link_edge_plan`], the single home of the end judgment.
fn resolve_link_edge<'a, M: McControl>(
    cache: &LinkPoolCache<'_, M>,
    plan: &'a CompiledPlan,
    a_key: &dpaa2_api::intent::compiled::ObjectKey,
    b_key: &dpaa2_api::intent::compiled::ObjectKey,
    children: &BTreeMap<ConstructName, DprcId>,
) -> Result<LinkEdgePlan<'a>, Error> {
    let (Some(a_obj), Some(b_obj)) = (
        plan.objects.iter().find(|o| o.key() == a_key),
        plan.objects.iter().find(|o| o.key() == b_key),
    ) else {
        return Ok(LinkEdgePlan::Skip);
    };
    let (Attributes::Dpni { cfg: a_cfg }, Attributes::Dpni { cfg: b_cfg }) =
        (a_obj.attributes(), b_obj.attributes())
    else {
        return Ok(LinkEdgePlan::Skip);
    };
    // Both ends carry the link name as their label (derive link-end dpnis).
    let label = a_obj.label();
    let root = cache.root;
    let (Some(a_id), Some(b_id)) = (
        link_container_id(root, a_obj.container(), children),
        link_container_id(root, b_obj.container(), children),
    ) else {
        return Ok(LinkEdgePlan::Skip);
    };
    let ends = cache.link_ends(plan, children)?;
    Ok(link_edge_plan(
        root,
        label,
        (a_id, a_cfg, ends.get(a_key).copied()),
        (b_id, b_cfg, ends.get(b_key).copied()),
    ))
}

/// Creates a root-resident end absent from the board, else returns the already-resolved end
/// (cross-dprc-links design D2). A created root dpni reads back unplugged; its plug follows the
/// connect (the populate-connect-bind order, cross-dprc-links design D4).
// The slot is moved out of the per-edge plan, so it is taken by value though its fields are Copy.
#[allow(clippy::needless_pass_by_value)]
fn materialize_link_end<M: McControl, K>(
    run: &Run<M, K>,
    slot: LinkSlot<'_>,
    cache: &LinkPoolCache<'_, M>,
) -> Result<WireEnd, ActError> {
    match slot {
        LinkSlot::Have(end) => Ok(end),
        LinkSlot::CreateRoot { label, cfg } => {
            let dpni = run.create_dpni(label, cfg)?;
            // The new row lands in the run's root, so the cached root rows are now stale (step 4).
            cache.invalidate(None);
            Ok(WireEnd {
                dpni,
                container: run.root(),
            })
        }
    }
}

/// Plugs a root-resident end after its fresh connect, skipping an end already plugged
/// (cross-dprc-links design D4): a root kernel dpni is plugged with `dprc assign --plugged=1`; a
/// child end is never plugged here (the VFIO handoff owns a child's plug face).
///
/// The plug-check reads no board (link-hardening task 5.1, S27): a `fresh` end was created this
/// pass and reads back unplugged by construction (the fake and restool both create unplugged; see
/// [`materialize_link_end`]), so it is plugged unconditionally; an already-resident end is judged
/// from its cached row — plugged when the row is present and plugged, plugged otherwise.
fn plug_root_link_end<M: McControl, K>(
    run: &Run<M, K>,
    end: WireEnd,
    cache: &LinkPoolCache<'_, M>,
    fresh: bool,
) -> Result<(), ActError> {
    let mc = &Acting::new(run.mc());
    let root = run.root();
    if end.container != root {
        return Ok(());
    }
    let object = ObjectRef::new(Family::Dpni, end.dpni.into_inner());
    let plugged = !fresh
        && cache
            .dpni_rows(None)?
            .iter()
            .any(|r| r.object == object && r.plugged);
    if !plugged {
        mc.dprc_assign(root, object, None, Some(true))?;
    }
    Ok(())
}

/// Whether any root demux consumer or dpsw member reads back absent or unplugged — the pre-pass
/// twin of [`materialize_root_fabric_dpnis`], judged from the cached root rows.
fn root_fabric_dpnis_pending<M: McControl>(
    cache: &LinkPoolCache<'_, M>,
    plan: &CompiledPlan,
    children: &BTreeMap<ConstructName, DprcId>,
    consumers: &[&PlannedObject],
) -> Result<bool, Error> {
    let paired = cache.fabric_dpnis(plan, children)?;
    let root_rows = cache.dpni_rows(None)?;
    Ok(consumers.iter().any(|o| {
        !paired
            .get(o.key())
            .is_some_and(|&row| root_rows.iter().any(|r| r.object == row && r.plugged))
    }))
}

/// Creates and plugs each absent root demux consumer or dpsw member through the root link-end
/// create and plug ([`materialize_link_end`], [`plug_root_link_end`]); a present one is plugged
/// only when its cached row reads unplugged (dpdmux-typestate design D9).
///
/// # Errors
/// Propagates a backend create/assign error.
fn materialize_root_fabric_dpnis<M: McControl, K>(
    run: &Run<M, K>,
    cache: &LinkPoolCache<'_, M>,
    plan: &CompiledPlan,
    children: &BTreeMap<ConstructName, DprcId>,
    consumers: Vec<&PlannedObject>,
) -> Result<(), ActError> {
    let root = run.root();
    for obj in consumers {
        let Attributes::Dpni { cfg: dpni_cfg } = obj.attributes() else {
            continue;
        };
        let present = cache.fabric_dpnis(plan, children)?.get(obj.key()).map(|r| {
            LinkSlot::Have(WireEnd {
                dpni: DpniId::new(r.ordinal()),
                container: root,
            })
        });
        let fresh = present.is_none();
        let slot = present.unwrap_or(LinkSlot::CreateRoot {
            label: obj.label(),
            cfg: dpni_cfg,
        });
        // The ls-addni shape, create then plug: the downlink connect follows in the demux pass, bind-before-connect (link_lifecycle.qnt bindBeforeConnectTest).
        let end = materialize_link_end(run, slot, cache)?;
        plug_root_link_end(run, end, cache, fresh)?;
    }
    Ok(())
}

/// The pre-pass verdict for one link edge (link-hardening task 5.1): a both-present edge is judged
/// in the pre-pass (its two connection reads feed dispatch unchanged), a create/pending edge is
/// deferred so its absent root ends materialize before it is judged.
enum EdgeVerdict {
    /// A both-present edge already judged pre-pass; the dispatch arm reuses this `WirePlan` rather
    /// than re-reading both connections (S27).
    Judged(WirePlan),
    /// A create/pending edge judged at dispatch, after any absent root end is materialized.
    Deferred,
}

/// Resolves and actuates one link edge at dispatch (link-hardening task 5.1, S27): a both-present
/// edge reuses its pre-pass [`WirePlan`]; a deferred edge materializes its absent root ends, reads
/// only a present end's connection (a freshly created end is disconnected by construction), then
/// connects at the common ancestor and plugs the root ends. Returns the actuated `(dpni, peer)` for
/// the post-dispatch read-back, or `None` when nothing fired (an already-wired or pending edge).
///
/// # Errors
/// Propagates a backend create/connect/assign error.
fn dispatch_link_edge<M: McControl, K>(
    run: &Run<M, K>,
    cache: &LinkPoolCache<'_, M>,
    plan: LinkEdgePlan<'_>,
    verdict: EdgeVerdict,
) -> Result<Option<(DpniId, ObjectRef)>, ActError> {
    let mc = &Acting::new(run.mc());
    let (wp, a_fresh, b_fresh) = match verdict {
        EdgeVerdict::Judged(wp) => (wp, false, false),
        EdgeVerdict::Deferred => {
            let LinkEdgePlan::Wire { a, b } = plan else {
                return Ok(None);
            };
            let a_fresh = matches!(a, LinkSlot::CreateRoot { .. });
            let b_fresh = matches!(b, LinkSlot::CreateRoot { .. });
            let a = materialize_link_end(run, a, cache)?;
            let b = materialize_link_end(run, b, cache)?;
            let a_obs = if a_fresh {
                None
            } else {
                mc.dprc_get_connection(a.dpni)?
            };
            let b_obs = if b_fresh {
                None
            } else {
                mc.dprc_get_connection(b.dpni)?
            };
            let wp = plan_wire(
                run.root(),
                LinkEndState::Resolved(a),
                LinkEndState::Resolved(b),
                a_obs,
                b_obs,
            );
            (wp, a_fresh, b_fresh)
        }
    };
    if let WirePlan::Connect(WireTransition::ConnectWire { a, b, ancestor }) = wp {
        let peer = ObjectRef::new(Family::Dpni, b.dpni.into_inner());
        mc.dprc_connect(ancestor, a.dpni, peer)?;
        plug_root_link_end(run, a, cache, a_fresh)?;
        plug_root_link_end(run, b, cache, b_fresh)?;
        return Ok(Some((a.dpni, peer)));
    }
    Ok(None)
}

/// Converges every declared dpni↔dpni link toward the compiled plan — the root-reconcile link
/// pass (cross-dprc-links task 5.2; reconciler reqs "representable in every container
/// arrangement" and "disconnect-before-reconnect"). Mirrors [`converge_population`]:
/// resolve → gate → dispatch → read-back verdict, the adapter drives and the pure
/// [`plan_wire`] judges.
///
/// The pass, in order:
/// - Resolves every link edge's two ends (reads only): present, a root end to create, or a
///   pending end (a child dpni not yet created — population's job — or a child container not yet
///   observed) that skips the edge this pass, level-triggered. Each container's dpni pool rows are
///   read ONCE per pass through a per-pass pool cache, so N edges cost one read per container, not
///   one per edge (link-hardening task 5.1, S27).
/// - Refuses before any mutation when a resolved end is held by a peer other than planned
///   ([`LinkOutcome::RewireRefused`]; DPRC-I5 disconnect-before-reconnect — never a silent
///   rewire), and gates the headline against `cfg.allow` (ADR-0015 decision 12): a root-end
///   create or a fresh connect is [`Class::Disruptive`].
/// - Creates each absent root end, connects each fresh pair at the common ancestor
///   ([`WireTransition::connect_wire`]'s resolved ancestor, the run's root), then plugs the root ends
///   — the populate-connect-bind order (cross-dprc-links design D4). A both-present edge reuses the
///   connection reads the pre-pass took, a freshly created end is known disconnected-and-unplugged
///   by construction, and the plug-check judges from the cached row — so the dispatch arm re-reads
///   neither the connection nor the plug state of an end the pass already knows (S27). An
///   already-wired edge connects nothing (idempotence in [`plan_wire`]).
/// - Creates and plugs each absent root demux consumer or dpsw member (`root_fabric_dpnis`)
///   through the same root-end create and plug, so the demux and switch passes find their dpni
///   (dpdmux-typestate design D9); a present one is only plugged when it reads back unplugged.
/// - Judges convergence by re-reading each actuated edge's connection; a miss is an
///   [`Error::Backend`] (the [`converge_population`] read-back precedent).
///
/// Idempotent and level-triggered: a fully-wired set resolves to all-`Nothing` and actuates
/// nothing, and a second pass over it does too.
///
/// # Errors
/// Propagates a backend read/create/connect/assign error, and reports an actuated edge that did
/// not read back connected as an [`Error::Backend`].
pub fn converge_links<M: McControl, K>(
    plan: &CompiledPlan,
    run: &Run<M, K>,
    cfg: ConvergeConfig,
) -> Result<LinkOutcome, ActError> {
    let mc = run.mc();
    let edges: Vec<(
        &dpaa2_api::intent::compiled::ObjectKey,
        &dpaa2_api::intent::compiled::ObjectKey,
    )> = plan
        .edges
        .iter()
        .filter_map(dpaa2_api::intent::compiled::Edge::link_edge_dpnis)
        .collect();
    let consumers = root_fabric_dpnis(plan);
    if edges.is_empty() && consumers.is_empty() {
        return Ok(LinkOutcome::Converged);
    }
    let root = run.root();
    let observed = mc.observe_containers()?;
    let children = children_of(plan, &observed)?;

    // Resolve first (reads only), so the held refusal and the gate are judged before any mutation.
    // One pool read per container feeds every edge's resolution through the pass cache (S27).
    let cache = LinkPoolCache::new(run);
    let mut plans = Vec::new();
    for (a_key, b_key) in edges {
        plans.push(resolve_link_edge(&cache, plan, a_key, b_key, &children)?);
    }

    // A held-end refusal changes nothing (DPRC-I5), so it is judged before the gate; a create or a
    // fresh connect raises the headline through its carried class. Each both-present edge's
    // `plan_wire` verdict is kept so the dispatch arm reuses it instead of re-reading both
    // connections (S27).
    let mut held = Vec::new();
    let mut headline = Class::default();
    let mut verdicts: Vec<EdgeVerdict> = Vec::with_capacity(plans.len());
    for p in &plans {
        match p {
            LinkEdgePlan::Wire {
                a: LinkSlot::Have(a),
                b: LinkSlot::Have(b),
            } => {
                let wp = plan_wire(
                    root,
                    LinkEndState::Resolved(*a),
                    LinkEndState::Resolved(*b),
                    mc.dprc_get_connection(a.dpni)?,
                    mc.dprc_get_connection(b.dpni)?,
                );
                if let WirePlan::HeldByOtherPeer(r) = &wp {
                    held.push(*r);
                }
                headline = headline.max(wp.class());
                verdicts.push(EdgeVerdict::Judged(wp));
            }
            LinkEdgePlan::Wire { a, b } => {
                // A mixed edge's lone present end, judged against its still-to-create peer, so a
                // foreign-held root end refuses before the missing peer is minted (link-hardening
                // review PASS2-F1; DPRC-I5).
                let lone = match (a, b) {
                    (LinkSlot::Have(e), LinkSlot::CreateRoot { .. })
                    | (LinkSlot::CreateRoot { .. }, LinkSlot::Have(e)) => Some(*e),
                    _ => None,
                };
                if let Some(have) = lone
                    && let WirePlan::HeldByOtherPeer(r) = plan_wire(
                        root,
                        LinkEndState::Resolved(have),
                        LinkEndState::Pending,
                        mc.dprc_get_connection(have.dpni)?,
                        None,
                    )
                {
                    held.push(r);
                }
                // An end to create means a fresh connect follows it.
                headline = headline.max(LinkDryRunAction::Connect.class());
                verdicts.push(EdgeVerdict::Deferred);
            }
            LinkEdgePlan::Skip => verdicts.push(EdgeVerdict::Deferred),
        }
    }
    if root_fabric_dpnis_pending(&cache, plan, &children, &consumers)? {
        // A root fabric dpni to create or plug means a fresh downlink or member connect follows it (dpdmux-typestate design D9).
        headline = headline.max(LinkDryRunAction::Connect.class());
    }
    if !held.is_empty() {
        for r in &held {
            tracing::debug!(refusal = %r, "link end held by a different peer; disconnect before reconnect");
        }
        return Ok(LinkOutcome::RewireRefused { refusals: held });
    }
    if headline > cfg.allow {
        tracing::debug!(%headline, allowed = %cfg.allow, "link convergence exceeds allowed disruption class");
        return Ok(LinkOutcome::DisruptionRefused {
            headline,
            allowed: cfg.allow,
        });
    }

    let mut actuated: Vec<(DpniId, ObjectRef)> = Vec::new();
    for (p, verdict) in plans.into_iter().zip(verdicts) {
        if let Some(edge) = dispatch_link_edge(run, &cache, p, verdict)? {
            actuated.push(edge);
        }
    }
    materialize_root_fabric_dpnis(run, &cache, plan, &children, consumers)?;
    for (dpni, peer) in actuated {
        if mc.dprc_get_connection(dpni)? != Some(peer) {
            return Err(Error::Backend(format!(
                "link {dpni} did not read back connected to {peer} after dispatch"
            ))
            .into());
        }
    }
    Ok(LinkOutcome::Converged)
}

/// The read-only plan for one dpni↔dpni link edge, the `intent plan` twin of a [`converge_links`]
/// dispatch step (cross-dprc-links task 5.5): the two plan ends, the issuing ancestor, the
/// link-edge provenance key, and the action the same resolution + [`plan_wire`] authority judges.
#[derive(Clone, Debug)]
pub struct LinkDryRun {
    /// The `a` end's plan key.
    pub a: ObjectKey,
    /// The `b` end's plan key.
    pub b: ObjectKey,
    /// The common ancestor the connect would be issued at.
    pub ancestor: DprcId,
    /// The link-edge provenance key, rendered as the operator's rule trace.
    pub provenance: ProvenanceKey,
    /// The action this pass would take.
    pub action: LinkDryRunAction,
}

/// Plans every dpni↔dpni link read-only — the exact connect [`converge_links`] would execute,
/// rendered by `intent plan` without dispatching (cross-dprc-links task 5.5). Reuses the same
/// `resolve_link_edge` resolution and [`plan_wire`] authority, so the predicted transition is
/// the one `intent apply` actuates. Each absent root fabric dpni [`converge_links`] creates follows as
/// a [`LinkDryRunAction::CreateRootFabricDpni`] row, both ends naming that dpni (bead
/// dpaa2-controlplane-eim).
///
/// # Errors
/// Propagates a backend read failure.
pub fn plan_links<M: McControl, K>(
    plan: &CompiledPlan,
    run: &Run<M, K>,
) -> Result<Vec<LinkDryRun>, Error> {
    let mc = run.mc();
    let root = run.root();
    let children = children_of(plan, &mc.observe_containers()?)?;
    // Read-only, so one pool read per container serves every edge's resolution (S27).
    let cache = LinkPoolCache::new(run);
    let mut out = Vec::new();
    for edge in &plan.edges {
        let Some((a_key, b_key)) = edge.link_edge_dpnis() else {
            continue;
        };
        let action = match resolve_link_edge(&cache, plan, a_key, b_key, &children)? {
            LinkEdgePlan::Skip => LinkDryRunAction::Pending,
            LinkEdgePlan::Wire {
                a: LinkSlot::Have(ea),
                b: LinkSlot::Have(eb),
            } => LinkDryRunAction::from(&plan_wire(
                root,
                LinkEndState::Resolved(ea),
                LinkEndState::Resolved(eb),
                mc.dprc_get_connection(ea.dpni)?,
                mc.dprc_get_connection(eb.dpni)?,
            )),
            // An end to create means a fresh connect follows it.
            LinkEdgePlan::Wire { .. } => LinkDryRunAction::Connect,
        };
        out.push(LinkDryRun {
            a: a_key.clone(),
            b: b_key.clone(),
            ancestor: root,
            provenance: edge.provenance().clone(),
            action,
        });
    }
    let consumers = root_fabric_dpnis(plan);
    if !consumers.is_empty() {
        let paired = cache.fabric_dpnis(plan, &children)?;
        for obj in consumers {
            if !paired.contains_key(obj.key()) {
                out.push(LinkDryRun {
                    a: obj.key().clone(),
                    b: obj.key().clone(),
                    ancestor: root,
                    provenance: obj.provenance().clone(),
                    action: LinkDryRunAction::CreateRootFabricDpni,
                });
            }
        }
    }
    Ok(out)
}

/// The standing child-keyed [`ChildDeferredVisibility`] obligations for `intent status`
/// (cross-dprc-links task 5.5): one per bound child whose plan still carries pending residents.
/// Display-only; it gates no convergence verdict (the same read [`converge_population`]'s consent
/// pre-pass judges, here surfaced not actuated).
///
/// # Errors
/// Propagates a backend/kernel read failure.
pub fn link_obligations<M: McControl, K: KernelControl>(
    plan: &CompiledPlan,
    mc: &M,
    kernel: &K,
) -> Result<Vec<ChildDeferredVisibility>, Error> {
    Ok(plan_population(plan, mc, kernel)?
        .iter()
        .filter(|cp| cp.vfio_bound() && !cp.is_converged())
        .map(|cp| ChildDeferredVisibility::new(cp.label.clone(), cp.child))
        .collect())
}

/// Reads MC state and enriches each DPNI with its kernel netdev name.
///
/// # Errors
/// Propagates backend/kernel read failures.
pub fn observe<M: McControl, K: KernelControl>(
    mc: &M,
    kernel: &K,
) -> Result<ObservedTopology, Error> {
    let mut topo = mc.observe()?;
    for dpni in &mut topo.dpnis {
        dpni.netdev = kernel.netdev_of(dpni.id)?;
    }
    Ok(topo)
}

/// Probes MC liveness by issuing an MC command and retrying until it responds or
/// `timeout` elapses (design D5; ADR-0003). Returns `true` once the MC answers.
///
/// The MC exposes no `firmware_version` sysfs attribute on the target, so readiness
/// can only be detected by a command that round-trips through the firmware — here,
/// `observe`.
///
/// # Errors
/// Never returns the backend error; a failed probe is a not-ready signal that is
/// retried. Returns `Ok(false)` on timeout.
pub fn wait_ready<M: McControl>(
    mc: &M,
    timeout: Duration,
    interval: Duration,
) -> Result<bool, Error> {
    let start = Instant::now();
    loop {
        match mc.observe() {
            Ok(_) => {
                tracing::info!("MC is responsive");
                return Ok(true);
            }
            Err(e) => {
                if start.elapsed() >= timeout {
                    tracing::error!(error = %e, "MC not ready before timeout");
                    return Ok(false);
                }
                tracing::debug!(error = %e, "MC not ready yet; retrying");
                sleep(interval);
            }
        }
    }
}

/// Drives the convergence loop to completion or deadline.
///
/// # Errors
/// Returns an error if a backend operation fails irrecoverably.
pub fn ensure<M: McControl, K: KernelControl>(
    desired: &DesiredTopology,
    run: &Run<M, K>,
    cfg: ConvergeConfig,
) -> Result<Outcome, ActError> {
    let opts = ReconcileOptions { prune: cfg.prune };
    let start = Instant::now();
    // Spans the whole run (not one apply pass) so a same-run rebuild is refused, not churned (pool-objects design D12; ADR-0008 §9).
    let mut created: HashMap<DpmacId, DpniId> = HashMap::new();

    loop {
        let observed = observe(run.mc(), run.kernel())?;
        let run_created: BTreeSet<DpniId> = created.values().copied().collect();
        let plan = reconcile_with(desired, &observed, opts, &run_created);
        log_plan(&observed, &plan);

        if plan.is_converged() {
            tracing::info!("converged");
            return Ok(Outcome::Converged);
        }

        // The loop-breaker exit, before the headline gate and deadline so a refusal never spins to the deadline (pool-objects design D12; ADR-0008 §9).
        if !plan.refusals.is_empty() {
            tracing::debug!(count = plan.refusals.len(), "same-run rebuild refused");
            return Ok(Outcome::RebuildRefused {
                refusals: plan.refusals,
            });
        }

        // Gate on the plan's headline before touching the board (ADR-0015 decision
        // 12): the run may proceed only when the headline is within the allowed
        // class, and disruptive is never implied.
        let headline = plan.headline();
        if headline > cfg.allow {
            tracing::debug!(%headline, allowed = %cfg.allow, "plan exceeds allowed disruption class");
            return Ok(Outcome::DisruptionRefused {
                headline,
                allowed: cfg.allow,
            });
        }

        if start.elapsed() >= cfg.deadline {
            let unconverged = unconverged_anchors(&plan);
            tracing::debug!(?unconverged, "deadline exceeded before convergence");
            return Ok(Outcome::DeadlineExceeded { unconverged });
        }

        apply(&plan, &observed, run, &mut created)?;
        sleep(cfg.poll_interval);
    }
}

/// Applies a plan's transitions once. Wait-only transitions (`Bind`) merely nudge
/// the kernel; the loop re-observes to detect the resulting netdev.
///
/// # Errors
/// Returns an error if any actuation fails.
// `created` is ensure's own run-scoped map, never a caller-chosen hasher.
#[allow(clippy::implicit_hasher)]
pub fn apply<M: McControl, K: KernelControl>(
    plan: &Plan,
    observed: &ObservedTopology,
    run: &Run<M, K>,
    created: &mut HashMap<DpmacId, DpniId>,
) -> Result<(), ActError> {
    let mc = &Acting::new(run.mc());
    let kernel = &Acting::new(run.kernel());
    for t in &plan.transitions {
        match t {
            Transition::Create { port, label, cfg } => {
                let id = run.create_dpni(label, cfg)?;
                created.insert(*port, id);
                tracing::info!(%port, %id, %label, "created dpni");
            }
            Transition::Connect { port } => {
                let id = resolve(*port, created, observed)?;
                run.connect(id, *port)?;
                tracing::info!(%port, %id, "connected dpni to dpmac");
            }
            Transition::SetMac { port, mac } => {
                let id = resolve(*port, created, observed)?;
                mc.set_mac(id, *mac)?;
                tracing::info!(%port, %id, %mac, "set dpni primary mac");
            }
            Transition::Bind { port } => {
                let id = resolve(*port, created, observed)?;
                kernel.bind(id)?;
                tracing::debug!(%port, %id, "nudged bind; awaiting netdev");
            }
            Transition::Disconnect { dpni } => {
                mc.dprc_disconnect(run.root(), *dpni)?;
                tracing::info!(%dpni, "disconnected dpni");
            }
            Transition::Unbind { proof } => {
                // After the disconnect severed the edge, before destroy — a destroy-while-bound is refused (ADR-0008 §8/§9).
                let dpni = proof.dpni();
                kernel.unbind(dpni)?;
                tracing::info!(%dpni, "unbound dpni from fsl_dpaa2_eth");
            }
            Transition::Destroy { dpni } => {
                mc.destroy(*dpni)?;
                tracing::info!(%dpni, "destroyed dpni");
            }
            Transition::SetLabel { dpni, label } => {
                // The matcher's relabel lowering (ADR-0015 decisions 9-10): set-label is
                // decision 9's repair verb, never a destroy/create.
                mc.set_label(*dpni, label)?;
                tracing::info!(%dpni, %label, "relabelled dpni to construct name");
            }
        }
    }
    Ok(())
}

/// Resolves the DPNI addressed by a port-anchored transition.
fn resolve(
    port: DpmacId,
    created: &HashMap<DpmacId, DpniId>,
    observed: &ObservedTopology,
) -> Result<DpniId, Error> {
    created
        .get(&port)
        .copied()
        .or_else(|| observed.dpni_connected_to(port).map(|d| d.id))
        .ok_or_else(|| Error::Backend(format!("no DPNI resolvable for {port}")))
}

/// The set of anchors a non-converged plan still needs to act on.
fn unconverged_anchors(plan: &Plan) -> Vec<DpmacId> {
    let mut anchors = Vec::new();
    for t in &plan.transitions {
        let anchor = match t {
            Transition::Create { port, .. }
            | Transition::Connect { port }
            | Transition::Bind { port }
            | Transition::SetMac { port, .. } => Some(*port),
            _ => None,
        };
        if let Some(a) = anchor
            && !anchors.contains(&a)
        {
            anchors.push(a);
        }
    }
    anchors
}

fn log_plan(observed: &ObservedTopology, plan: &Plan) {
    tracing::debug!(
        dpnis = observed.dpnis.len(),
        dpmacs = observed.dpmacs.len(),
        transitions = plan.transitions.len(),
        "observed state and computed plan"
    );
    for d in &plan.drift {
        tracing::warn!(dpni = %d.dpni, attribute = %d.attribute, detail = %d.detail, "immutable drift refused");
    }
    for a in &plan.assertions {
        tracing::warn!(port = %a.port, field = %a.field, detail = %a.detail, "assert-only mismatch");
    }
}

#[cfg(test)]
mod tests {
    use dpaa2_api::families::dprc::Options;
    use dpaa2_api::intent::compiled::{Container, ProvenanceKey};
    use dpaa2_api::plan::dprc::{ConsumerContainer, ContainerPlan, ContainerVerdict};

    use super::*;

    /// A declared container with no matching convergence (count drift) is a loud
    /// `Error::Backend`, not a silent zip truncation (synthesis row 9).
    #[test]
    fn pair_containers_rejects_mismatched_lengths() {
        let convergence = ConsumerConvergence {
            container: ConsumerContainer {
                tenant: "router".into(),
                label: "router".into(),
                options: Options::DEFAULT,
                placement: Container::Root,
                provenance: ProvenanceKey::new("router", "dprc", ""),
            },
            plan: ContainerPlan::new(),
            verdict: ContainerVerdict::Converged,
        };
        // One declared convergence, zero paired objects: the undispatched-container drift.
        let err = pair_containers(&[], std::slice::from_ref(&convergence))
            .expect_err("mismatched lengths must be a loud error");
        assert!(matches!(err, Error::Backend(_)));
    }

    /// The root-reconcile link pass at the engine seam, driven through the in-memory fake
    /// (cross-dprc-links task 5.2): dpni↔dpni links wire in every container arrangement —
    /// root↔root (create + connect + plug + idempotent re-run), root↔child, and child↔child — the
    /// disruption gate refuses below `Disruptive`, and a held end is a typed rewire refusal.
    mod links {
        use dpaa2_api::contract::fake::FakeBackend;
        use dpaa2_api::core::model::ObjectRef;
        use dpaa2_api::families::dpni::DpniCfg;
        use dpaa2_api::families::dprc::Options;
        use dpaa2_api::intent::refuse::{Compiled, compile};
        use dpaa2_api::intent::{
            Dataplane, Intent, Isolation, Link, Tenant, TenantRef, kernel_tenant,
        };
        use dpaa2_api::testkit::ref_inventory;

        use super::*;

        const LINK: &str = "l0";

        fn link_cfg(allow: Class) -> ConvergeConfig {
            ConvergeConfig {
                deadline: Duration::from_secs(5),
                poll_interval: Duration::ZERO,
                prune: false,
                allow,
            }
        }

        fn isolated(name: TenantName) -> Tenant {
            Tenant {
                name,
                dataplane: Dataplane::UserspacePoll,
                max_cores: 16,
                isolation: Isolation::Isolated,
                renamed: None,
                priority: None,
            }
        }

        fn link(a: TenantRef, b: TenantRef) -> Link {
            Link {
                name: LINK.into(),
                interface_a: a,
                interface_b: b,
                renamed: None,
            }
        }

        fn compiled(tenants: Vec<Tenant>, l: Link) -> Compiled {
            let intent = Intent {
                tenants,
                links: vec![l],
                ..Intent::empty()
            };
            compile(&intent, &ref_inventory(16)).expect("the link intent compiles")
        }

        // root↔child: the kernel end in dprc.1 and an isolated tenant's end in its own child (two
        // tenants sharing one container refuse at compile; design D4; matcher-unification).
        fn compiled_root_child() -> Compiled {
            compiled(
                vec![kernel_tenant(16), isolated("neta".into())],
                link(TenantRef::Kernel, TenantRef::from_name("neta".into())),
            )
        }

        fn link_label() -> ConstructName {
            ConstructName::from(LINK)
        }

        fn link_rows(mc: &FakeBackend, scope: Option<DprcId>) -> Vec<ObjectRef> {
            mc.observe_pool(scope, Family::Dpni)
                .unwrap()
                .into_iter()
                .filter(|r| r.label.as_str() == LINK)
                .map(|r| r.object)
                .collect()
        }

        fn plugged_ref(mc: &FakeBackend, object: ObjectRef) -> bool {
            mc.observe_pool(None, Family::Dpni)
                .unwrap()
                .iter()
                .any(|r| r.object == object && r.plugged)
        }

        fn connection(mc: &FakeBackend, object: ObjectRef) -> Option<ObjectRef> {
            mc.dprc_get_connection(DpniId::new(object.ordinal()))
                .unwrap()
        }

        // Registers an observed child container and seeds one link-end dpni in it, as the child
        // population would have (Half A), returning the seeded dpni's ref.
        fn seed_child_end(mc: &FakeBackend, tenant: &str) -> (DprcId, ObjectRef) {
            let label = ConstructName::from(tenant);
            let child = mc
                .dprc_create(FakeBackend::DEFAULT_ROOT, Options::DEFAULT, &label)
                .expect("child container");
            let id = mc
                .create_dpni_in(child, &DpniCfg::defaults(), &link_label())
                .expect("seed child link dpni");
            (child, ObjectRef::new(Family::Dpni, id.into_inner()))
        }

        /// D5 row 14 (design D4; matcher-unification): two child containers labelled `neta`
        /// make the container pass and the passes keyed on the children map refuse with one
        /// named refusal, and nothing is dispatched.
        #[test]
        fn duplicate_label_container_refuses_identically_at_every_site() {
            let compiled = compiled_root_child();
            let mc = FakeBackend::new();
            let label = ConstructName::from("neta");
            let a = mc
                .dprc_create(FakeBackend::DEFAULT_ROOT, Options::DEFAULT, &label)
                .unwrap();
            let b = mc
                .dprc_create(FakeBackend::DEFAULT_ROOT, Options::DEFAULT, &label)
                .unwrap();
            let before = mc.audit().len();

            let text = |r: Result<(), Error>| match r {
                Err(Error::Config(text)) => text,
                other => panic!("a duplicate refuses at match: {other:?}"),
            };
            let containers = text(plan_containers(&compiled.plan, &mc).map(drop));
            assert!(
                containers.contains("dprc `neta`")
                    && containers.contains(&format!(
                        "dprc.{}, dprc.{}",
                        a.into_inner(),
                        b.into_inner()
                    )),
                "the refusal names both rows: {containers}"
            );
            assert_eq!(
                text(plan_population(&compiled.plan, &mc, &mc).map(drop)),
                containers
            );
            assert_eq!(
                text(
                    plan_links(
                        &compiled.plan,
                        &Run::new(&mc, &mc, FakeBackend::DEFAULT_ROOT)
                    )
                    .map(drop)
                ),
                containers
            );
            assert_eq!(
                text(
                    converge_containers(
                        &compiled.plan,
                        &Run::new(&mc, &mc, FakeBackend::DEFAULT_ROOT),
                        link_cfg(Class::Disruptive)
                    )
                    .map(drop)
                    .map_err(|e| e.cause)
                ),
                containers
            );
            assert_eq!(
                text(
                    converge_links(
                        &compiled.plan,
                        &Run::new(&mc, &mc, FakeBackend::DEFAULT_ROOT),
                        link_cfg(Class::Disruptive)
                    )
                    .map(drop)
                    .map_err(|e| e.cause)
                ),
                containers
            );
            assert_eq!(
                mc.audit().len(),
                before,
                "nothing dispatched: {:?}",
                mc.audit()
            );
        }

        #[test]
        fn root_end_creates_connects_plugs_and_is_idempotent() {
            // The headline: a root↔child link with its child end resident — the root dpni created,
            // connected at the ancestor, plugged — and a second pass actuates nothing.
            let compiled = compiled_root_child();
            let mc = FakeBackend::new();
            let (_child, child_end) = seed_child_end(&mc, "neta");

            assert_eq!(
                converge_links(
                    &compiled.plan,
                    &Run::new(&mc, &mc, FakeBackend::DEFAULT_ROOT),
                    link_cfg(Class::Disruptive)
                )
                .unwrap(),
                LinkOutcome::Converged
            );
            let ends = link_rows(&mc, None);
            assert_eq!(ends.len(), 1, "the root link dpni created");
            assert_eq!(
                connection(&mc, ends[0]),
                Some(child_end),
                "wired to each other"
            );
            assert_eq!(
                connection(&mc, child_end),
                Some(ends[0]),
                "symmetric endpoint"
            );
            assert!(
                plugged_ref(&mc, ends[0]),
                "the root end plugged after the connect"
            );

            // Idempotent re-run: no second root dpni, no re-connect.
            let audit = mc.audit().len();
            assert_eq!(
                converge_links(
                    &compiled.plan,
                    &Run::new(&mc, &mc, FakeBackend::DEFAULT_ROOT),
                    link_cfg(Class::Disruptive)
                )
                .unwrap(),
                LinkOutcome::Converged
            );
            assert_eq!(link_rows(&mc, None).len(), 1, "no second root dpni");
            assert_eq!(mc.audit().len(), audit, "the re-run actuates nothing");
        }

        #[test]
        fn root_to_child_connects_at_the_ancestor() {
            // A root↔child link: the child end is already resident (population's), the root end is
            // created here and the two connect at the ancestor.
            let compiled = compiled(
                vec![kernel_tenant(16), isolated("neta".into())],
                link(TenantRef::Kernel, TenantRef::from_name("neta".into())),
            );
            let mc = FakeBackend::new();
            let (_child, child_end) = seed_child_end(&mc, "neta");

            assert_eq!(
                converge_links(
                    &compiled.plan,
                    &Run::new(&mc, &mc, FakeBackend::DEFAULT_ROOT),
                    link_cfg(Class::Disruptive)
                )
                .unwrap(),
                LinkOutcome::Converged
            );
            let root_ends = link_rows(&mc, None);
            assert_eq!(root_ends.len(), 1, "the root end is created");
            assert_eq!(
                connection(&mc, root_ends[0]),
                Some(child_end),
                "root end wired to the child end at the ancestor"
            );
            assert!(plugged_ref(&mc, root_ends[0]), "the root end is plugged");
        }

        #[test]
        fn child_to_child_connects_both_resident_ends() {
            // A child↔child link: both ends are already resident, so nothing is created — the pass
            // connects the two child dpnis at the ancestor.
            let compiled = compiled(
                vec![isolated("neta".into()), isolated("netb".into())],
                link(
                    TenantRef::from_name("neta".into()),
                    TenantRef::from_name("netb".into()),
                ),
            );
            let mc = FakeBackend::new();
            let (_a, a_end) = seed_child_end(&mc, "neta");
            let (_b, b_end) = seed_child_end(&mc, "netb");

            assert_eq!(
                converge_links(
                    &compiled.plan,
                    &Run::new(&mc, &mc, FakeBackend::DEFAULT_ROOT),
                    link_cfg(Class::Disruptive)
                )
                .unwrap(),
                LinkOutcome::Converged
            );
            assert!(link_rows(&mc, None).is_empty(), "no root dpni created");
            assert_eq!(
                connection(&mc, a_end),
                Some(b_end),
                "the two child ends wired"
            );
            assert_eq!(connection(&mc, b_end), Some(a_end), "symmetric endpoint");
        }

        #[test]
        fn below_disruptive_is_refused_and_changes_nothing() {
            // A root↔child link needs its root end created, so the headline is Disruptive; a
            // Hitless allow refuses and nothing is created.
            let compiled = compiled_root_child();
            let mc = FakeBackend::new();
            seed_child_end(&mc, "neta");
            assert_eq!(
                converge_links(
                    &compiled.plan,
                    &Run::new(&mc, &mc, FakeBackend::DEFAULT_ROOT),
                    link_cfg(Class::Hitless)
                )
                .unwrap(),
                LinkOutcome::DisruptionRefused {
                    headline: Class::Disruptive,
                    allowed: Class::Hitless,
                }
            );
            assert!(
                link_rows(&mc, None).is_empty(),
                "nothing created under refusal"
            );
        }

        #[test]
        fn an_end_held_by_another_peer_is_a_rewire_refusal() {
            // DPRC-I5: a root end already wired to a foreign peer is a typed rewire refusal, and the
            // pass changes nothing — no silent reconnect.
            let compiled = compiled_root_child();
            let mc = FakeBackend::new();
            let a = mc.create_dpni(&link_label(), &DpniCfg::defaults()).unwrap();
            seed_child_end(&mc, "neta");
            let foreign = mc
                .create_dpni(&ConstructName::from("foreign"), &DpniCfg::defaults())
                .unwrap();
            let foreign_ref = ObjectRef::new(Family::Dpni, foreign.into_inner());
            mc.dprc_connect(FakeBackend::DEFAULT_ROOT, a, foreign_ref)
                .unwrap();

            let outcome = converge_links(
                &compiled.plan,
                &Run::new(&mc, &mc, FakeBackend::DEFAULT_ROOT),
                link_cfg(Class::Disruptive),
            )
            .unwrap();
            match outcome {
                LinkOutcome::RewireRefused { refusals } => {
                    assert_eq!(refusals.len(), 1);
                    assert_eq!(refusals[0].observed_peer, foreign_ref);
                }
                other => panic!("expected a rewire refusal, got {other:?}"),
            }
            assert_eq!(
                connection(&mc, ObjectRef::new(Family::Dpni, a.into_inner())),
                Some(foreign_ref),
                "the held end is not silently rewired"
            );
        }

        #[test]
        fn a_mixed_edge_foreign_held_end_refuses_before_any_create() {
            // PASS2-F1: the child end exists under the link label wired to a foreign peer, its root
            // peer not yet created — the mixed edge refuses before the missing dpni is minted (DPRC-I5).
            let compiled = compiled_root_child();
            let mc = FakeBackend::new();
            let (_child, a) = seed_child_end(&mc, "neta");
            let a = DpniId::new(a.ordinal());
            let foreign = mc
                .create_dpni(&ConstructName::from("foreign"), &DpniCfg::defaults())
                .unwrap();
            let foreign_ref = ObjectRef::new(Family::Dpni, foreign.into_inner());
            mc.dprc_connect(FakeBackend::DEFAULT_ROOT, a, foreign_ref)
                .unwrap();
            let before = mc.observe_pool(None, Family::Dpni).unwrap().len();

            let outcome = converge_links(
                &compiled.plan,
                &Run::new(&mc, &mc, FakeBackend::DEFAULT_ROOT),
                link_cfg(Class::Disruptive),
            )
            .unwrap();
            match outcome {
                LinkOutcome::RewireRefused { refusals } => {
                    assert_eq!(refusals.len(), 1);
                    assert_eq!(refusals[0].observed_peer, foreign_ref);
                    assert_eq!(
                        refusals[0].planned_peer, None,
                        "the planned peer is to-create"
                    );
                }
                other => panic!("expected a rewire refusal, got {other:?}"),
            }
            assert_eq!(
                mc.observe_pool(None, Family::Dpni).unwrap().len(),
                before,
                "no dpni is created under the refusal"
            );
        }
    }

    /// The bound-child post-bind healing at the engine seam (cross-dprc-links task 5.3): a child
    /// bound to vfio-fsl-mc whose plan still needs residents is healed under a Disruptive consent —
    /// its pending creates dispatched, ONE rebind cycle, the post-rebind re-observation the sole
    /// verdict (ADR-0017 decision 2/3) — and is a typed drift refusal under a lesser allow.
    mod healing {
        use dpaa2_api::contract::fake::FakeBackend;
        use dpaa2_api::contract::{ActObject, ActVerb};
        use dpaa2_api::core::model::{DpmacId, MacMode};
        use dpaa2_api::families::pool_lifecycle::RawDriver;
        use dpaa2_api::intent::refuse::{Compiled, compile};
        use dpaa2_api::intent::{Dataplane, Intent, Isolation, Port, Tenant, TenantRef};
        use dpaa2_api::testkit::ref_inventory;

        use super::*;

        fn compiled_router() -> Compiled {
            let router = Tenant {
                name: "router".into(),
                dataplane: Dataplane::UserspacePoll,
                max_cores: 16,
                isolation: Isolation::Isolated,
                renamed: None,
                priority: None,
            };
            let port = |name: ConstructName, dpmac: u32| Port {
                name,
                dpmac: DpmacId::new(dpmac),
                rate: 10_000,
                tenant: TenantRef::from_name("router".into()),
                mac: None,
                mac_mode: MacMode::Assert,
                renamed: None,
            };
            let intent = Intent {
                tenants: vec![router],
                ports: vec![port("wan0".into(), 7), port("wan1".into(), 9)],
                ..Intent::empty()
            };
            compile(&intent, &ref_inventory(16)).expect("the router intent compiles")
        }

        fn disruptive() -> ConvergeConfig {
            ConvergeConfig {
                allow: Class::Disruptive,
                ..ConvergeConfig::default()
            }
        }

        fn count(mc: &FakeBackend, family: Family) -> usize {
            mc.observe_pool(Some(DprcId::new(2)), family).unwrap().len()
        }

        #[test]
        fn a_refused_container_create_names_the_create() {
            let compiled = compiled_router();
            let mc = FakeBackend::new()
                .with_dprc_create_refusal(Error::Backend("no container for you".to_owned()));
            let error = converge_containers(
                &compiled.plan,
                &Run::new(&mc, &mc, FakeBackend::DEFAULT_ROOT),
                disruptive(),
            )
            .unwrap_err();
            let act = error.act.expect("the refused create names its act");
            assert_eq!(act.verb, ActVerb::Create);
            assert!(matches!(
                act.object,
                ActObject::New {
                    family: Family::Dprc,
                    ..
                }
            ));
            assert_eq!(act.container, Some(FakeBackend::DEFAULT_ROOT));
            assert!(
                matches!(&error.cause, Error::Backend(detail) if detail == "no container for you")
            );
        }

        fn vfio_unbinds(mc: &FakeBackend) -> usize {
            mc.audit()
                .iter()
                .filter(|e| e.starts_with("vfio_unbind:"))
                .count()
        }

        // A reference router whose child container is created and already bound to vfio-fsl-mc, so
        // its empty plan reads bound-and-unconverged (the ADR-0017 post-bind drift the heal targets).
        fn bound_empty_child() -> (Compiled, FakeBackend) {
            let compiled = compiled_router();
            let mc =
                FakeBackend::new().with_bound_dprc(DprcId::new(2), RawDriver::from("vfio-fsl-mc"));
            converge_containers(
                &compiled.plan,
                &Run::new(&mc, &mc, FakeBackend::DEFAULT_ROOT),
                disruptive(),
            )
            .expect("container");
            (compiled, mc)
        }

        #[test]
        fn consent_heals_a_bound_child_in_one_rebind_cycle() {
            let (compiled, mc) = bound_empty_child();
            assert_eq!(
                converge_population(
                    &compiled.plan,
                    &Run::new(&mc, &mc, FakeBackend::DEFAULT_ROOT),
                    disruptive()
                )
                .unwrap(),
                PopulationOutcome::Converged
            );
            assert_eq!(
                count(&mc, Family::Dpbp),
                2,
                "the trio resident is healed (ADR board case)"
            );
            assert_eq!(
                count(&mc, Family::Dpni),
                2,
                "the dpni rides the same child-keyed path"
            );
            assert_eq!(count(&mc, Family::Dpcon), 10);
            assert_eq!(vfio_unbinds(&mc), 1, "exactly one rebind cycle");
        }

        #[test]
        fn a_lesser_allow_refuses_with_the_typed_child_residue() {
            let (compiled, mc) = bound_empty_child();
            match converge_population(
                &compiled.plan,
                &Run::new(&mc, &mc, FakeBackend::DEFAULT_ROOT),
                ConvergeConfig::default(),
            )
            .unwrap()
            {
                PopulationOutcome::DriftRefused {
                    label,
                    cause,
                    residue,
                } => {
                    assert_eq!(label.as_str(), "router");
                    assert_eq!(cause, DriftCause::RebindDeclined);
                    assert!(residue.to_string().contains("hidden from the kernel"));
                }
                other => panic!("expected a declined-consent drift refusal, got {other:?}"),
            }
            assert_eq!(
                count(&mc, Family::Dpni),
                0,
                "nothing created under a declined consent"
            );
            assert_eq!(count(&mc, Family::Dpbp), 0);
            assert_eq!(
                vfio_unbinds(&mc),
                0,
                "no rebind cycle under a declined consent"
            );
        }

        #[test]
        fn a_healed_child_re_run_issues_nothing() {
            let (compiled, mc) = bound_empty_child();
            converge_population(
                &compiled.plan,
                &Run::new(&mc, &mc, FakeBackend::DEFAULT_ROOT),
                disruptive(),
            )
            .unwrap();
            assert_eq!(
                converge_population(
                    &compiled.plan,
                    &Run::new(&mc, &mc, FakeBackend::DEFAULT_ROOT),
                    disruptive()
                )
                .unwrap(),
                PopulationOutcome::Converged
            );
            assert_eq!(count(&mc, Family::Dpni), 2, "no resident re-created");
            assert_eq!(count(&mc, Family::Dpbp), 2);
            assert_eq!(
                vfio_unbinds(&mc),
                1,
                "no second rebind cycle on the idempotent re-run"
            );
        }
    }

    /// Root-scope pool convergence at the engine seam, driven through the in-memory fake
    /// (pool-objects task 3.4): the phase-1 laws — grow, free-only shrink, prune,
    /// shrink-below-draw refusal, the disruption gate, and idempotence — exercised offline.
    mod pool {
        use dpaa2_api::contract::fake::FakeBackend;
        use dpaa2_api::contract::{ActObject, ActVerb};
        use dpaa2_api::core::model::{MacMode, ObjectRef};
        use dpaa2_api::families::pool_lifecycle::{ObservedPoolObject, PoolDisposition, RawLabel};
        use dpaa2_api::intent::refuse::{Compiled, compile};
        use dpaa2_api::intent::{Intent, Port, TenantRef, kernel_tenant};
        use dpaa2_api::testkit::ref_inventory;

        use super::*;

        // The reserved kernel tenant terminating one 25G port: its dpni and pool companions
        // compile into the root container (Tenant::container ⇒ Root), so the plan carries a
        // real per-family root requirement to converge.
        fn compiled_kernel() -> Compiled {
            let intent = Intent {
                tenants: vec![kernel_tenant(16)],
                ports: vec![Port {
                    name: "lan0".into(),
                    dpmac: DpmacId::new(4),
                    rate: 25_000,
                    tenant: TenantRef::from_name("kernel".into()),
                    mac: None,
                    mac_mode: MacMode::Assert,
                    renamed: None,
                }],
                ..Intent::empty()
            };
            compile(&intent, &ref_inventory(16)).expect("kernel intent compiles")
        }

        fn pool_cfg() -> ConvergeConfig {
            ConvergeConfig {
                deadline: Duration::from_secs(5),
                poll_interval: Duration::ZERO,
                prune: false,
                // Pool creates/destroys are disruptive; the convergence tests allow it.
                allow: Class::Disruptive,
            }
        }

        fn count(mc: &FakeBackend, family: Family) -> i64 {
            i64::try_from(mc.observe_pool(None, family).unwrap().len()).unwrap()
        }

        // Seeds a plugged root dpbp; `drawn` sets the orthogonal draw facet a kernel-face would observe (pool-objects design D10).
        fn seeded(ord: u32, label: RawLabel, drawn: bool) -> ObservedPoolObject {
            ObservedPoolObject {
                object: ObjectRef::new(Family::Dpbp, ord),
                label,
                plugged: true,
                drawn,
            }
        }

        #[test]
        fn a_refused_root_pool_create_names_the_create() {
            let compiled = compiled_kernel();
            let mc = FakeBackend::new()
                .with_inventory(ref_inventory(16))
                .with_global_pool(Family::Dpbp, 0);
            let error = converge_pools(
                &compiled.plan,
                &Run::new(&mc, &mc, FakeBackend::DEFAULT_ROOT),
                pool_cfg(),
                PoolPass::Grow,
            )
            .unwrap_err();
            let act = error.act.expect("the refused pool create names its act");
            assert_eq!(act.verb, ActVerb::Create);
            assert!(matches!(
                act.object,
                ActObject::New {
                    family: Family::Dpbp,
                    ..
                }
            ));
            assert_eq!(act.container, None);
            assert!(matches!(error.cause, Error::McStatus { status: 0x8 }));
        }

        #[test]
        fn converge_pools_grows_root_to_the_derived_counts_and_is_idempotent() {
            let compiled = compiled_kernel();
            let mc = FakeBackend::new().with_inventory(ref_inventory(16));

            assert_eq!(
                converge_pools(
                    &compiled.plan,
                    &Run::new(&mc, &mc, FakeBackend::DEFAULT_ROOT),
                    pool_cfg(),
                    PoolPass::Grow
                )
                .unwrap(),
                PoolOutcome::Converged
            );
            // Each trio family reads back its derived count; dpio reads back its seat count.
            for family in POOL_TRIO {
                let req = derived_requirement(&compiled.plan, &Container::Root, family);
                assert_eq!(count(&mc, family.family()), req, "{}", family.name());
            }
            assert_eq!(
                count(&mc, Family::Dpio),
                derived_seats(&compiled.plan, &Container::Root)
            );

            // A second pass over the converged root creates nothing (idempotent).
            let before: Vec<i64> = [Family::Dpmcp, Family::Dpbp, Family::Dpcon, Family::Dpio]
                .map(|f| count(&mc, f))
                .to_vec();
            assert_eq!(
                converge_pools(
                    &compiled.plan,
                    &Run::new(&mc, &mc, FakeBackend::DEFAULT_ROOT),
                    pool_cfg(),
                    PoolPass::Grow
                )
                .unwrap(),
                PoolOutcome::Converged
            );
            let after: Vec<i64> = [Family::Dpmcp, Family::Dpbp, Family::Dpcon, Family::Dpio]
                .map(|f| count(&mc, f))
                .to_vec();
            assert_eq!(before, after, "a converged root is not grown a second time");
        }

        #[test]
        fn converge_pools_prunes_a_foreign_free_root_object() {
            let compiled = compiled_kernel();
            // Never-plugged ⇒ the root prune target (ADR-0020 decision 4).
            let foreign = ObservedPoolObject {
                object: ObjectRef::new(Family::Dpbp, 99),
                label: RawLabel::from("vendor"),
                plugged: false,
                drawn: false,
            };
            let mc = FakeBackend::new()
                .with_inventory(ref_inventory(16))
                .with_pool_object(FakeBackend::DEFAULT_ROOT, foreign.clone());

            // Grow-first tops up the deficit; shrink-last reclaims the foreign object (pool-objects design D10).
            assert_eq!(
                converge_pools(
                    &compiled.plan,
                    &Run::new(&mc, &mc, FakeBackend::DEFAULT_ROOT),
                    pool_cfg(),
                    PoolPass::Grow
                )
                .unwrap(),
                PoolOutcome::Converged
            );
            assert_eq!(
                converge_pools(
                    &compiled.plan,
                    &Run::new(&mc, &mc, FakeBackend::DEFAULT_ROOT),
                    pool_cfg(),
                    PoolPass::Shrink
                )
                .unwrap(),
                PoolOutcome::Converged
            );
            let dpbps = mc.observe_pool(None, Family::Dpbp).unwrap();
            assert!(
                !dpbps.iter().any(|o| o.object == foreign.object),
                "the foreign-free dpbp is reclaimed"
            );
            assert_eq!(
                count(&mc, Family::Dpbp),
                derived_requirement(&compiled.plan, &Container::Root, PoolFamily::Dpbp)
            );
        }

        /// Root grow-only: a managed surplus is never reclaimed; it renders as reboot-required residue (ADR-0020; rootSurplusResidueTest).
        #[test]
        fn converge_pools_reports_a_root_managed_surplus_as_residue() {
            let compiled = compiled_kernel();
            let req = derived_requirement(&compiled.plan, &Container::Root, PoolFamily::Dpbp);
            let mut mc = FakeBackend::new().with_inventory(ref_inventory(16));
            for ord in 0..u32::try_from(req + 2).unwrap() {
                mc = mc.with_pool_object(
                    FakeBackend::DEFAULT_ROOT,
                    seeded(ord, RawLabel::from(KERNEL), false),
                );
            }

            assert_eq!(
                converge_pools(
                    &compiled.plan,
                    &Run::new(&mc, &mc, FakeBackend::DEFAULT_ROOT),
                    pool_cfg(),
                    PoolPass::Shrink
                )
                .unwrap(),
                PoolOutcome::Converged
            );
            assert_eq!(
                count(&mc, Family::Dpbp),
                req + 2,
                "root surplus is never reclaimed at runtime"
            );

            let drift = plan_pools(&compiled.plan, &mc).unwrap();
            let dpbp = drift
                .families
                .iter()
                .find(|f| f.family == PoolFamily::Dpbp)
                .expect("dpbp drift");
            assert_eq!(
                dpbp.residue(),
                PoolDisposition::RebootRequired(dpaa2_api::families::pool_lifecycle::PoolResidue {
                    family: PoolFamily::Dpbp,
                    observed: req + 2,
                    required: req,
                })
            );
        }

        /// Root drawn-ness is unobservable, so a requirement below draw NEVER refuses at root — the below-draw refusal is child-scoped (ADR-0020 decision 3).
        #[test]
        fn converge_pools_never_refuses_below_draw_at_root() {
            let compiled = compiled_kernel();
            let req = derived_requirement(&compiled.plan, &Container::Root, PoolFamily::Dpbp);
            let mut mc = FakeBackend::new().with_inventory(ref_inventory(16));
            for ord in 0..u32::try_from(req + 1).unwrap() {
                mc = mc.with_pool_object(
                    FakeBackend::DEFAULT_ROOT,
                    seeded(ord, RawLabel::from(KERNEL), true),
                );
            }

            match converge_pools(
                &compiled.plan,
                &Run::new(&mc, &mc, FakeBackend::DEFAULT_ROOT),
                pool_cfg(),
                PoolPass::Shrink,
            )
            .unwrap()
            {
                PoolOutcome::Converged => {}
                other => panic!("root never refuses below draw, got {other:?}"),
            }
            assert_eq!(count(&mc, Family::Dpbp), req + 1);

            let drift = plan_pools(&compiled.plan, &mc).unwrap();
            assert!(drift.shrink_refusal().is_none(), "root raises no refusal");
            let dpbp = drift
                .families
                .iter()
                .find(|f| f.family == PoolFamily::Dpbp)
                .expect("dpbp drift");
            assert_eq!(
                dpbp.residue(),
                PoolDisposition::RebootRequired(dpaa2_api::families::pool_lifecycle::PoolResidue {
                    family: PoolFamily::Dpbp,
                    observed: req + 1,
                    required: req,
                })
            );
        }

        #[test]
        fn converge_pools_refuses_a_disruptive_pass_on_a_hitless_run() {
            let compiled = compiled_kernel();
            let mc = FakeBackend::new().with_inventory(ref_inventory(16));
            let cfg = ConvergeConfig {
                allow: Class::Hitless,
                ..pool_cfg()
            };
            assert_eq!(
                converge_pools(
                    &compiled.plan,
                    &Run::new(&mc, &mc, FakeBackend::DEFAULT_ROOT),
                    cfg,
                    PoolPass::Grow
                )
                .unwrap(),
                PoolOutcome::DisruptionRefused {
                    headline: Class::Disruptive,
                    allowed: Class::Hitless,
                }
            );
            assert!(
                mc.observe_pool(None, Family::Dpbp).unwrap().is_empty(),
                "a refused run actuates nothing"
            );
        }

        #[test]
        fn plan_pools_reports_drift_read_only() {
            let compiled = compiled_kernel();
            let mc = FakeBackend::new().with_inventory(ref_inventory(16));
            let drift = plan_pools(&compiled.plan, &mc).unwrap();

            assert_eq!(drift.families.len(), POOL_TRIO.len());
            // A fresh board needs grows, so the headline is disruptive.
            assert_eq!(drift.headline(), Class::Disruptive);
            assert!(drift.shrink_refusal().is_none());
            // Read-only: the census dispatched nothing.
            assert_eq!(
                mc.observe_pool(None, Family::Dpbp).unwrap(),
                [] as [dpaa2_api::families::pool_lifecycle::ObservedPoolObject; 0]
            );
            // The drift covers the trio families and the dpio seats.
            assert_eq!(
                drift.families.iter().map(|f| f.family).collect::<Vec<_>>(),
                POOL_TRIO
            );
            assert_eq!(drift.dpio_observed, 0);
            assert_eq!(
                drift.dpio_required,
                derived_seats(&compiled.plan, &Container::Root)
            );
        }

        #[test]
        fn admission_refuses_an_over_budget_intent_before_any_verb() {
            // Every companion is pending, so the draw exceeds zero headroom and admission refuses
            // (resource-aware-orchestration task 5.1). Reads only: nothing is dispatched (ADR-0023 design D7/D8).
            let compiled = compiled_kernel();
            let mc = FakeBackend::new().with_inventory(ref_inventory(16));

            let (admission, _drift, _switches) = plan_admission(
                &compiled.plan,
                &Run::new(&mc, &mc, FakeBackend::DEFAULT_ROOT),
            )
            .unwrap();
            let refusals = admission
                .verdict
                .expect_err("the over-budget intent is refused");
            assert!(
                refusals
                    .iter()
                    .any(|r| matches!(r, AdmissionRefusal::Pool { .. })),
                "a pool budget is named: {refusals:?}"
            );
            assert!(
                mc.created_cfgs().is_empty(),
                "no dpni was created before the refusal"
            );
            assert!(
                mc.audit().is_empty(),
                "no create/destroy verb reached the board: {:?}",
                mc.audit()
            );
        }

        #[test]
        fn admission_admits_a_converged_board_with_zero_free() {
            // Spec scenario "A converged intent re-admits" (ADR-0023 design D8/D7): nothing pending, nothing dispatched.
            let compiled = compiled_kernel();
            let mut mc = FakeBackend::new().with_inventory(ref_inventory(16));
            for family in POOL_TRIO {
                let label = root_family_label(&compiled.plan, family.family());
                let req = derived_requirement(&compiled.plan, &Container::Root, family);
                for ord in 0..u32::try_from(req).unwrap() {
                    mc = mc.with_pool_object(
                        FakeBackend::DEFAULT_ROOT,
                        ObservedPoolObject {
                            object: ObjectRef::new(family.family(), ord),
                            label: RawLabel::from(label.as_str()),
                            plugged: true,
                            drawn: true,
                        },
                    );
                }
            }
            let seats = derived_seats(&compiled.plan, &Container::Root);
            for ord in 0..u32::try_from(seats).unwrap() {
                mc = mc.with_pool_object(
                    FakeBackend::DEFAULT_ROOT,
                    ObservedPoolObject {
                        object: ObjectRef::new(Family::Dpio, ord),
                        label: RawLabel::from(KERNEL),
                        plugged: true,
                        drawn: true,
                    },
                );
            }

            let before = mc.audit().len();
            let (admission, _drift, _switches) = plan_admission(
                &compiled.plan,
                &Run::new(&mc, &mc, FakeBackend::DEFAULT_ROOT),
            )
            .unwrap();
            assert!(
                admission.verdict.is_ok(),
                "a converged board re-admits: {:?}",
                admission.verdict
            );
            assert!(
                admission.draw.pool.is_empty() && admission.draw.fdb == 0,
                "the pending draw is empty: {:?}",
                admission.draw
            );
            for row in &admission.face.pools {
                if let dpaa2_api::plan::capacity::PoolHeadroom::Free(n) = row.headroom {
                    assert_eq!(n, 0, "{:?} shows zero free headroom", row.family);
                }
            }
            assert_eq!(mc.audit().len(), before, "admission dispatched nothing");
        }
    }

    /// Child-population convergence at the engine seam (pool-objects design D10): a probe-
    /// discovered below-draw surfaces as the typed [`PopulationOutcome::ShrinkRefused`] on the
    /// operator surface, not an [`Error`].
    mod population {
        use std::collections::BTreeMap;

        use dpaa2_api::contract::fake::FakeBackend;
        use dpaa2_api::contract::{ActObject, ActVerb};
        use dpaa2_api::core::model::{DpmacId, MacMode, ObjectRef};
        use dpaa2_api::families::dprc::ContainerState;
        use dpaa2_api::families::pool_lifecycle::{
            ObservedPoolObject, RawLabel, derived_requirement,
        };
        use dpaa2_api::intent::refuse::{Compiled, compile};
        use dpaa2_api::intent::{Dataplane, Intent, Isolation, Port, Tenant, TenantRef};
        use dpaa2_api::plan::dprc::ObservedContainer;
        use dpaa2_api::testkit::ref_inventory;

        use super::*;

        // The reference userspace-poll router (two 10G ports, T = 5), whose objects compile
        // into a child container.
        fn compiled_router() -> Compiled {
            let router = Tenant {
                name: "router".into(),
                dataplane: Dataplane::UserspacePoll,
                max_cores: 16,
                isolation: Isolation::Isolated,
                renamed: None,
                priority: None,
            };
            let port = |name: ConstructName, dpmac: u32| Port {
                name,
                dpmac: DpmacId::new(dpmac),
                rate: 10_000,
                tenant: TenantRef::from_name("router".into()),
                mac: None,
                mac_mode: MacMode::Assert,
                renamed: None,
            };
            let intent = Intent {
                tenants: vec![router],
                ports: vec![
                    port(ConstructName::from("wan0"), 7),
                    port(ConstructName::from("wan1"), 9),
                ],
                ..Intent::empty()
            };
            compile(&intent, &ref_inventory(16)).expect("intent compiles")
        }

        fn pop_cfg() -> ConvergeConfig {
            ConvergeConfig {
                deadline: Duration::from_secs(5),
                poll_interval: Duration::ZERO,
                prune: false,
                allow: Class::Disruptive,
            }
        }

        #[test]
        fn a_refused_child_pool_create_names_the_create() {
            let compiled = compiled_router();
            let child = DprcId::new(2);
            let mc = FakeBackend::new()
                .with_container(
                    child,
                    ObservedContainer {
                        state: ContainerState::Created,
                        options: Options::DEFAULT,
                        label: ConstructName::from("router"),
                        placement: Container::Child("router".into()),
                        residents: BTreeMap::new(),
                    },
                )
                .with_global_pool(Family::Dpbp, 0);
            let error = converge_population(
                &compiled.plan,
                &Run::new(&mc, &mc, FakeBackend::DEFAULT_ROOT),
                pop_cfg(),
            )
            .unwrap_err();
            let act = error.act.expect("the refused child create names its act");
            assert_eq!(act.verb, ActVerb::Create);
            assert!(matches!(
                act.object,
                ActObject::New {
                    family: Family::Dpbp,
                    ..
                }
            ));
            assert_eq!(act.container, Some(child));
            assert!(matches!(error.cause, Error::McStatus { status: 0x8 }));
        }

        #[test]
        fn child_discovered_draw_is_a_typed_shrink_refused_outcome() {
            let compiled = compiled_router();
            let child = DprcId::new(2);
            let container = Container::Child("router".into());
            let req = derived_requirement(&compiled.plan, &container, PoolFamily::Dpbp);

            // A created, unbound child labelled "router" plus req+1 in-use dpbp: the census
            // reads them free (restool-shaped), so the plan emits a destroy the probe refuses.
            let mut mc = FakeBackend::new().with_container(
                child,
                ObservedContainer {
                    state: ContainerState::Created,
                    options: Options::DEFAULT,
                    label: ConstructName::from("router"),
                    placement: Container::Child("router".into()),
                    residents: BTreeMap::new(),
                },
            );
            for ord in 0..=req {
                mc = mc.with_in_use_pool_object(
                    child,
                    ObservedPoolObject {
                        object: ObjectRef::new(Family::Dpbp, u32::try_from(ord).unwrap()),
                        label: RawLabel::from("router"),
                        plugged: true,
                        drawn: false,
                    },
                );
            }

            match converge_population(
                &compiled.plan,
                &Run::new(&mc, &mc, FakeBackend::DEFAULT_ROOT),
                pop_cfg(),
            )
            .unwrap()
            {
                PopulationOutcome::ShrinkRefused { label, refusal } => {
                    assert_eq!(label.as_str(), "router");
                    assert_eq!(refusal.family, PoolFamily::Dpbp);
                    assert_eq!(refusal.requirement, req);
                    assert_eq!(refusal.drawn, req + 1);
                }
                other => panic!("expected a typed ShrinkRefused, got {other:?}"),
            }
        }
    }

    /// The switched-domain create/teardown pass and the ADR-0023 completeness guard, driven
    /// through the in-memory fake (dpsw-typestate task 6.4): create order (create → connects →
    /// plug), interposition sever-first, idempotence, the drift destroy-and-recreate's
    /// unbind-before-destroy order, the allow gate, the undeclared-dpsw prune, and the guard refusal.
    mod switched {
        use std::collections::BTreeMap;

        use dpaa2_api::contract::DpswDetail;
        use dpaa2_api::contract::fake::FakeBackend;
        use dpaa2_api::core::model::{DpmacId, MacMode, ObjectRef};
        use dpaa2_api::families::dpsw::{
            BroadcastCfg, ComponentType, FdbAgingTime, FloodingCfg, MaxFdbEntries, MaxFdbMcGroups,
            MaxFdbs, MaxVlans, NumIfs, ObservedOpts,
        };
        use dpaa2_api::intent::refuse::{Compiled, compile};
        use dpaa2_api::intent::{
            Crypto, Dataplane, Fabric, Intent, Isolation, Member, Port, Switching, Tenant,
            TenantRef, kernel_tenant,
        };
        use dpaa2_api::testkit::ref_inventory;

        use super::*;

        fn disruptive() -> ConvergeConfig {
            ConvergeConfig {
                allow: Class::Disruptive,
                prune: true,
                ..ConvergeConfig::default()
            }
        }

        /// The V-DPSW-5 switched-domain operand built in Rust (mirrors
        /// `models/board/V-DPSW-5/intent-a.toml`): the `edge` userspace-poll tenant joins a
        /// kernel-forwarded dpsw whose uplink is the wired dpmac.7, member order `[uplink, edge]`.
        fn compiled_switched() -> Compiled {
            let edge = Tenant {
                name: "edge".into(),
                dataplane: Dataplane::UserspacePoll,
                max_cores: 16,
                isolation: Isolation::Isolated,
                renamed: None,
                priority: None,
            };
            let uplink = Port {
                name: "uplink".into(),
                dpmac: DpmacId::new(7),
                rate: 10_000,
                tenant: TenantRef::Kernel,
                mac: None,
                mac_mode: MacMode::Assert,
                renamed: None,
            };
            let lan = Fabric {
                name: "lan".into(),
                switching: Switching::Hardware,
                forwarded_by: "kernel".into(),
                members: vec![Member::Port("uplink".into()), Member::Tenant("edge".into())],
                mac_table_size: Some(256),
                renamed: None,
            };
            let mut intent = Intent {
                tenants: vec![edge],
                ports: vec![uplink],
                fabrics: vec![lan],
                ..Intent::empty()
            };
            crate::complete_kernel(&mut intent, 16);
            compile(&intent, &ref_inventory(16)).expect("the switched intent compiles")
        }

        /// Stands up the prerequisite board state a switched-domain create reads: the child
        /// containers and the member dpnis the population pass creates.
        fn with_populated_members(c: &Compiled) -> FakeBackend {
            let mc = FakeBackend::new().with_inventory(ref_inventory(16));
            converge_containers(
                &c.plan,
                &Run::new(&mc, &mc, FakeBackend::DEFAULT_ROOT),
                disruptive(),
            )
            .expect("containers");
            converge_population(
                &c.plan,
                &Run::new(&mc, &mc, FakeBackend::DEFAULT_ROOT),
                disruptive(),
            )
            .expect("population");
            mc
        }

        fn index_of(audit: &[String], prefix: &str) -> usize {
            audit
                .iter()
                .position(|e| e.starts_with(prefix))
                .unwrap_or_else(|| panic!("no audit entry `{prefix}` in {audit:?}"))
        }

        /// A clean observed detail with the given port count — all sig lines present, no escape.
        fn detail_with_num_ifs(num_ifs: u16) -> DpswDetail {
            DpswDetail {
                num_ifs: NumIfs::new(num_ifs).ok(),
                max_vlans: MaxVlans::new(16).ok(),
                max_fdbs: MaxFdbs::new(num_ifs).ok(),
                max_fdb_entries: MaxFdbEntries::new(512).ok(),
                fdb_aging_time: FdbAgingTime::new(300).ok(),
                max_fdb_mc_groups: MaxFdbMcGroups::new(32).ok(),
                component_type: Some(ComponentType::CVlan),
                flooding_cfg: Some(FloodingCfg::PerFdb),
                broadcast_cfg: Some(BroadcastCfg::PerFdb),
                mem_size: None,
                options: Some(ObservedOpts::empty()),
                ifaces: BTreeMap::new(),
            }
        }

        // The dpsw twin of the fresh-board demux preview: plan_switches resolves no peer, so a fresh board previews the create without erring (bead dpaa2-controlplane-eim).
        #[test]
        fn a_fresh_board_previews_the_switch_without_erring() {
            let c = compiled_switched();
            let mc = FakeBackend::new().with_inventory(ref_inventory(16));
            let work = plan_switches(&c.plan, &Run::new(&mc, &mc, FakeBackend::DEFAULT_ROOT))
                .expect("the preview never errs");
            assert!(
                matches!(
                    work[..],
                    [SwitchWork {
                        verdict: SwitchVerdict::Create,
                        ..
                    }]
                ),
                "the lone dpsw previews its create"
            );
            assert!(mc.audit().is_empty(), "no verb reached the board");
        }

        /// The switch-pass conformance twin (design D6 item 3; matcher-unification; D5 rows
        /// 6, 15): after a converge beside a foreign root dpsw, each member dpni the switch
        /// faces resolves as `match_board` restricted to (dpni, container) pairs it, and the
        /// dpsw the pass judges present is the one the relation pairs over the root dpsw rows.
        #[test]
        fn switch_pass_resolution_is_the_relation_restricted() {
            use dpaa2_api::plan::matcher::{
                BoardObject, ConfigFacet, Handle, MatchObject, MatchVerdict, match_board,
            };
            let c = compiled_switched();
            let mc = with_populated_members(&c);
            let lan = planned_root_dpsws(&c.plan)[0];
            let cfg = cfg_from_attributes(lan.attributes()).unwrap();
            mc.create_dpsw_in(None, &cfg, &ConstructName::from("other"))
                .unwrap();
            converge_switches(
                &c.plan,
                &Run::new(&mc, &mc, FakeBackend::DEFAULT_ROOT),
                disruptive(),
            )
            .unwrap();

            let fabric = super::demuxed::fabric_pass(&c, &mc);
            assert_eq!(fabric.len(), 1, "the edge member resolves: {fabric:?}");
            assert_eq!(fabric, super::demuxed::fabric_relation(&c, &mc));

            let board: BTreeSet<BoardObject> = mc
                .observe_pool(None, Family::Dpsw)
                .unwrap()
                .into_iter()
                .map(|r| BoardObject {
                    family: Family::Dpsw,
                    handle: Handle::new(r.object.ordinal()),
                    label: Some(ConstructName::from(r.label.as_str())),
                    container: Container::Root,
                    anchor: BTreeSet::new(),
                    peer: None,
                    config: ConfigFacet::Anchored,
                })
                .collect();
            let compiled = BTreeSet::from([MatchObject {
                family: Family::Dpsw,
                name: lan.label().clone(),
                row: 0,
                container: Container::Root,
                anchor: BTreeSet::new(),
                peer: None,
                config: ConfigFacet::Anchored,
                from: None,
            }]);
            let MatchVerdict::Ok(verdict) = match_board(&board, &compiled) else {
                panic!("a lone lan row never refuses");
            };
            assert_eq!(
                verdict.pairs.len(),
                1,
                "the relation pairs the created dpsw"
            );
            let work =
                plan_switches(&c.plan, &Run::new(&mc, &mc, FakeBackend::DEFAULT_ROOT)).unwrap();
            assert!(
                matches!(
                    work[..],
                    [SwitchWork {
                        verdict: SwitchVerdict::Converged,
                        ..
                    }]
                ),
                "the pass judges the paired row present"
            );
        }

        /// D5 row 15 (design D4; matcher-unification): two root dpsw rows labelled `lan` with
        /// one config refuse at match naming both rows, and the pass dispatches nothing.
        #[test]
        fn duplicate_label_dpsws_refuse_naming_both_rows() {
            let c = compiled_switched();
            let mc = with_populated_members(&c);
            let lan = planned_root_dpsws(&c.plan)[0];
            let cfg = cfg_from_attributes(lan.attributes()).unwrap();
            let a = mc.create_dpsw_in(None, &cfg, lan.label()).unwrap();
            let b = mc.create_dpsw_in(None, &cfg, lan.label()).unwrap();
            let before = mc.audit().len();

            let Err(Error::Config(text)) =
                plan_switches(&c.plan, &Run::new(&mc, &mc, FakeBackend::DEFAULT_ROOT))
            else {
                panic!("a duplicate label refuses at match");
            };
            assert!(
                text.contains("dpsw `lan`") && text.contains(&format!("{a}, {b}")),
                "the refusal names both rows: {text}"
            );
            assert!(
                converge_switches(
                    &c.plan,
                    &Run::new(&mc, &mc, FakeBackend::DEFAULT_ROOT),
                    disruptive()
                )
                .is_err()
            );
            assert!(
                !mc.audit()[before..]
                    .iter()
                    .any(|e| e.starts_with("create_dpsw:") || e.starts_with("connect_switch_port:")),
                "nothing dispatched: {:?}",
                mc.audit()
            );
        }

        #[test]
        fn create_orders_create_then_connects_then_plug() {
            let c = compiled_switched();
            let mc = with_populated_members(&c);

            assert_eq!(
                converge_switches(
                    &c.plan,
                    &Run::new(&mc, &mc, FakeBackend::DEFAULT_ROOT),
                    disruptive()
                )
                .unwrap(),
                SwitchOutcome::Converged
            );

            let audit = mc.audit();
            let create = index_of(&audit, "create_dpsw:");
            let plug = index_of(&audit, "plug_dpsw:");
            let connects: Vec<usize> = audit
                .iter()
                .enumerate()
                .filter(|(_, e)| e.starts_with("connect_switch_port:"))
                .map(|(i, _)| i)
                .collect();
            assert_eq!(connects.len(), 2, "both fabric edges connect: {audit:?}");
            assert!(
                create < connects[0],
                "create precedes the connects: {audit:?}"
            );
            assert!(
                *connects.iter().max().unwrap() < plug,
                "the plug lands last, after every connect: {audit:?}"
            );
            // The uplink connect faces bare dpmac.7 (the ADR-0022 uplink edge row).
            assert!(
                audit.iter().any(|e| e.contains("->dpmac.7")),
                "the uplink port faces dpmac.7: {audit:?}"
            );
            // The created dpsw reads back plugged.
            let row = mc
                .observe_pool(None, Family::Dpsw)
                .unwrap()
                .into_iter()
                .find(|r| r.label.as_str() == "lan")
                .expect("the lan dpsw is present");
            assert!(row.plugged, "the dpsw is plugged after the create");
        }

        #[test]
        fn second_run_is_idempotent_and_dispatches_nothing() {
            let c = compiled_switched();
            let mc = with_populated_members(&c);
            converge_switches(
                &c.plan,
                &Run::new(&mc, &mc, FakeBackend::DEFAULT_ROOT),
                disruptive(),
            )
            .unwrap();
            let creates_before = mc
                .audit()
                .iter()
                .filter(|e| e.starts_with("create_dpsw:"))
                .count();

            assert_eq!(
                converge_switches(
                    &c.plan,
                    &Run::new(&mc, &mc, FakeBackend::DEFAULT_ROOT),
                    disruptive()
                )
                .unwrap(),
                SwitchOutcome::Converged
            );
            let creates_after = mc
                .audit()
                .iter()
                .filter(|e| e.starts_with("create_dpsw:"))
                .count();
            assert_eq!(creates_before, 1, "one create on the first run");
            assert_eq!(
                creates_after, 1,
                "the second run creates nothing (idempotence)"
            );
        }

        #[test]
        fn interposition_severs_before_the_switch_is_created() {
            let c = compiled_switched();
            // The uplink dpmac.7 already faces a dpni (the flat edge the switched convergence
            // re-homes): the pass severs it before wiring (dpsw-typestate design D10).
            let mc =
                with_populated_members(&c).with_connected_dpni(DpniId::new(99), DpmacId::new(7));

            converge_switches(
                &c.plan,
                &Run::new(&mc, &mc, FakeBackend::DEFAULT_ROOT),
                disruptive(),
            )
            .unwrap();
            let audit = mc.audit();
            let sever = index_of(&audit, "disconnect:dpni.99");
            let create = index_of(&audit, "create_dpsw:");
            assert!(
                sever < create,
                "the dpni–dpmac sever precedes the switch create: {audit:?}"
            );
        }

        #[test]
        fn child_container_dpni_on_the_uplink_severs_before_create() {
            // The V-DPSW-5 witness shape (dpsw-typestate design D10): the edge tenant's
            // CHILD-container dpni stands flat on dpmac.7 first, so the detection must reach it
            // through the child-container sweep, not just the root `connected_to` edge.
            let c = compiled_switched();
            let mc = with_populated_members(&c);
            let edge_id = mc
                .observe_containers()
                .unwrap()
                .iter()
                .find(|(_, cont)| cont.label.as_str() == "edge")
                .map(|(id, _)| *id)
                .expect("the edge child container exists");
            let member = mc
                .observe_pool(Some(edge_id), Family::Dpni)
                .unwrap()
                .into_iter()
                .next()
                .expect("the edge member dpni exists");
            let member_dpni = DpniId::new(member.object.ordinal());
            mc.dprc_connect(
                FakeBackend::DEFAULT_ROOT,
                member_dpni,
                ObjectRef::new(Family::Dpmac, 7),
            )
            .expect("seed the flat child dpni↔dpmac.7 edge");

            converge_switches(
                &c.plan,
                &Run::new(&mc, &mc, FakeBackend::DEFAULT_ROOT),
                disruptive(),
            )
            .unwrap();
            let audit = mc.audit();
            let sever = index_of(&audit, &format!("disconnect:{member_dpni}"));
            let create = index_of(&audit, "create_dpsw:");
            assert!(
                sever < create,
                "the child dpni–dpmac sever precedes the switch create: {audit:?}"
            );
        }

        #[test]
        fn cfg_drift_recreates_with_unbind_before_destroy() {
            let c = compiled_switched();
            let mc = with_populated_members(&c);
            // A standing dpsw labelled `lan` whose observed signature (4 ports) drifts from the
            // compiled 2-port plan: the repair is destroy-and-recreate, never in-place.
            let old = ObjectRef::new(Family::Dpsw, 77);
            let mc = mc.with_dpsw_object(
                FakeBackend::DEFAULT_ROOT,
                old,
                &"lan".into(),
                detail_with_num_ifs(4),
            );

            assert_eq!(
                converge_switches(
                    &c.plan,
                    &Run::new(&mc, &mc, FakeBackend::DEFAULT_ROOT),
                    disruptive()
                )
                .unwrap(),
                SwitchOutcome::Converged
            );
            let audit = mc.audit();
            let unbind = index_of(&audit, "unbind_current:dpsw.77");
            let destroy = index_of(&audit, "destroy:dpsw.77");
            let create = index_of(&audit, "create_dpsw:");
            assert!(
                unbind < destroy,
                "the kernel unbind precedes the destroy (ADR-0008 §8): {audit:?}"
            );
            assert!(
                destroy < create,
                "the destroy precedes the recreate: {audit:?}"
            );
        }

        #[test]
        fn allow_gate_refuses_below_disruptive_and_changes_nothing() {
            let c = compiled_switched();
            let mc = with_populated_members(&c);
            let hitless = ConvergeConfig {
                allow: Class::Hitless,
                ..ConvergeConfig::default()
            };

            match converge_switches(
                &c.plan,
                &Run::new(&mc, &mc, FakeBackend::DEFAULT_ROOT),
                hitless,
            )
            .unwrap()
            {
                SwitchOutcome::DisruptionRefused { headline, allowed } => {
                    assert_eq!(headline, Class::Disruptive);
                    assert_eq!(allowed, Class::Hitless);
                }
                SwitchOutcome::Converged => panic!("a disruptive create must refuse below allow"),
            }
            assert!(
                !mc.audit().iter().any(|e| e.starts_with("create_dpsw:")),
                "nothing is created under the refused gate"
            );
        }

        #[test]
        fn port_beyond_num_ifs_refuses_typed_before_any_dispatch() {
            // DPSW-I10 on the live path (dpsw-hardening design D1 fold): a fabric-edge beyond the
            // created num_ifs (2 here) is SwitchPlan::PortOverflow; no intent compiles one, so inject it witness-built at ifx 5.
            let mut c = compiled_switched();
            let dpsw_key = c
                .plan
                .objects
                .iter()
                .find(|o| {
                    matches!(o.attributes(), Attributes::Dpsw { .. })
                        && o.container() == &Container::Root
                })
                .expect("the lan dpsw is planned")
                .key()
                .clone();
            let mc = with_populated_members(&c);
            let lan = Fabric {
                name: "lan".into(),
                switching: Switching::Hardware,
                forwarded_by: "kernel".into(),
                members: vec![],
                mac_table_size: Some(256),
                renamed: None,
            };
            c.plan
                .edges
                .insert(lan.edge(&dpsw_key, 5, AttachPoint::Mac(DpmacId::new(9))));

            let err = converge_switches(
                &c.plan,
                &Run::new(&mc, &mc, FakeBackend::DEFAULT_ROOT),
                disruptive(),
            )
            .expect_err("a beyond-num_ifs edge must refuse typed");
            match &err.cause {
                Error::SwitchPortOverflow(overflow) => assert_eq!(
                    overflow.offending,
                    [5].into_iter().collect(),
                    "the overflow names the beyond-num_ifs port: {overflow:?}"
                ),
                other => {
                    panic!("port overflow must surface as Error::SwitchPortOverflow, got {other:?}")
                }
            }
            let audit = mc.audit();
            for verb in [
                "create_dpsw:",
                "connect_switch_port:",
                "plug_dpsw:",
                "disconnect:",
            ] {
                assert!(
                    !audit.iter().any(|e| e.starts_with(verb)),
                    "no `{verb}` mutation before the typed refusal: {audit:?}"
                );
            }
        }

        #[test]
        fn prune_tears_down_an_undeclared_dpsw_unbind_before_destroy() {
            let c = compiled_switched();
            let mc = FakeBackend::new().with_inventory(ref_inventory(16));
            // A managed-labelled root dpsw the plan does not declare (`ghost`): a prune candidate.
            let ghost = ObjectRef::new(Family::Dpsw, 42);
            let mc = mc.with_dpsw_object(
                FakeBackend::DEFAULT_ROOT,
                ghost,
                &"ghost".into(),
                detail_with_num_ifs(2),
            );

            match prune_family(&c.plan, &mc, &mc, disruptive(), Family::Dpsw, |mc, o| {
                mc.destroy_dpsw(None, o)
            })
            .unwrap()
            {
                FamilyPruneOutcome::Pruned { pruned, .. } => assert_eq!(pruned, vec![ghost]),
                other => panic!("expected the ghost dpsw pruned, got {other:?}"),
            }
            let audit = mc.audit();
            let unbind = index_of(&audit, "unbind_current:dpsw.42");
            let destroy = index_of(&audit, "destroy:dpsw.42");
            assert!(
                unbind < destroy,
                "the kernel unbind precedes the destroy (ADR-0008 §8): {audit:?}"
            );
            assert!(
                mc.observe_pool(None, Family::Dpsw).unwrap().is_empty(),
                "the ghost dpsw is gone after the prune"
            );
        }

        #[test]
        fn prune_without_the_prune_flag_reports_only() {
            let c = compiled_switched();
            let ghost = ObjectRef::new(Family::Dpsw, 42);
            let mc = FakeBackend::new()
                .with_inventory(ref_inventory(16))
                .with_dpsw_object(
                    FakeBackend::DEFAULT_ROOT,
                    ghost,
                    &"ghost".into(),
                    detail_with_num_ifs(2),
                );
            let no_prune = ConvergeConfig {
                allow: Class::Disruptive,
                prune: false,
                ..ConvergeConfig::default()
            };
            match prune_family(&c.plan, &mc, &mc, no_prune, Family::Dpsw, |mc, o| {
                mc.destroy_dpsw(None, o)
            })
            .unwrap()
            {
                FamilyPruneOutcome::ReportOnly { candidates, .. } => {
                    assert_eq!(candidates, vec![ghost]);
                }
                other => panic!("expected report-only, got {other:?}"),
            }
            assert!(
                !mc.audit().iter().any(|e| e.starts_with("destroy:")),
                "nothing is destroyed without --prune"
            );
        }

        #[test]
        fn reify_guard_refuses_a_construct_with_no_executor() {
            // A crypto block compiles to a dpseci, which no ensure pass reifies today: the guard
            // refuses it typed rather than dropping it silently (ADR-0023 "no dead family").
            let scratch = Tenant {
                name: "scratch".into(),
                dataplane: Dataplane::UserspacePoll,
                max_cores: 16,
                isolation: Isolation::Isolated,
                renamed: None,
                priority: None,
            };
            let intent = Intent {
                tenants: vec![scratch],
                crypto: vec![Crypto {
                    tenant: "scratch".into(),
                    flows: 4,
                }],
                ..Intent::empty()
            };
            let c = compile(&intent, &ref_inventory(16)).expect("the crypto intent compiles");
            match reify_guard(&c.plan) {
                Err(refusal) => {
                    assert_eq!(refusal.family, Family::Dpseci);
                    // The refusal names the dpseci dispatch row's retirement trigger verbatim
                    // (ADR-0023 design D10), the string the task 3.2 twin compares against the model.
                    assert_eq!(refusal.trigger, "crypto-provisioning change");
                    let message = refusal.to_string();
                    assert!(message.contains("cannot reify"));
                    assert!(message.contains(refusal.trigger));
                }
                Ok(()) => panic!("a dpseci construct has no executor and must be refused"),
            }

            // The switched plan names only reifiable constructs (dpni/dprc/dpsw/companions).
            assert!(reify_guard(&compiled_switched().plan).is_ok());
        }

        /// The kernel as a member of its own hardware fabric: its host-port dpni is a root dpni
        /// that only the `lan.ifN<->dpni` edge carries (bead dpaa2-controlplane-6pd).
        fn kernel_member_intent() -> Intent {
            let uplink = Port {
                name: "uplink".into(),
                dpmac: DpmacId::new(7),
                rate: 10_000,
                tenant: TenantRef::Kernel,
                mac: None,
                mac_mode: MacMode::Assert,
                renamed: None,
            };
            let lan = Fabric {
                name: "lan".into(),
                switching: Switching::Hardware,
                forwarded_by: KERNEL.into(),
                members: vec![Member::Port("uplink".into()), Member::Tenant(KERNEL.into())],
                mac_table_size: Some(256),
                renamed: None,
            };
            let mut intent = Intent {
                ports: vec![uplink],
                fabrics: vec![lan],
                ..Intent::empty()
            };
            crate::complete_kernel(&mut intent, 16);
            intent
        }

        /// Runs every apply pass in pipeline order, asserting each converges or prunes nothing.
        pub(super) fn all_ensure_passes(intent: &Intent, c: &Compiled, mc: &FakeBackend) {
            all_ensure_passes_on(intent, c, mc, FakeBackend::DEFAULT_ROOT);
        }

        /// [`all_ensure_passes`] on a board opened at `root`.
        pub(super) fn all_ensure_passes_on(
            intent: &Intent,
            c: &Compiled,
            mc: &FakeBackend,
            root: DprcId,
        ) {
            let cfg = disruptive();
            let run = Run::new(mc, mc, root);
            let (admission, _drift, _switches) = plan_admission(&c.plan, &run).unwrap();
            assert!(admission.verdict.is_ok(), "{:?}", admission.verdict);
            let grown = converge_pools(&c.plan, &run, cfg, PoolPass::Grow).unwrap();
            assert!(matches!(grown, PoolOutcome::Converged), "{grown:?}");
            let desired = c.desired_topology_root(intent);
            assert_eq!(ensure(&desired, &run, cfg).unwrap(), Outcome::Converged);
            assert_eq!(
                converge_containers(&c.plan, &run, cfg).unwrap(),
                ContainerOutcome::Converged
            );
            assert_eq!(
                converge_population(&c.plan, &run, cfg).unwrap(),
                PopulationOutcome::Converged
            );
            assert_eq!(
                converge_links(&c.plan, &run, cfg).unwrap(),
                LinkOutcome::Converged
            );
            assert_eq!(
                converge_switches(&c.plan, &run, cfg).unwrap(),
                SwitchOutcome::Converged
            );
            assert_eq!(
                converge_demuxes(&c.plan, &run, cfg).unwrap(),
                DemuxOutcome::Converged
            );
            assert!(matches!(
                prune_containers(&c.plan, &run, cfg).unwrap(),
                PruneOutcome::Clean
            ));
            assert!(matches!(
                prune_family(&c.plan, mc, mc, cfg, Family::Dpdmux, |mc, o| mc
                    .destroy_dpdmux(None, o))
                .unwrap(),
                FamilyPruneOutcome::Clean {
                    family: Family::Dpdmux
                }
            ));
            assert!(matches!(
                prune_family(&c.plan, mc, mc, cfg, Family::Dpsw, |mc, o| mc
                    .destroy_dpsw(None, o))
                .unwrap(),
                FamilyPruneOutcome::Clean {
                    family: Family::Dpsw
                }
            ));
            assert!(matches!(
                prune_root_dpnis(&c.plan, &run, cfg).unwrap(),
                RootDpniPruneOutcome::Clean
            ));
            let shrunk = converge_pools(&c.plan, &run, cfg, PoolPass::Shrink).unwrap();
            assert!(matches!(shrunk, PoolOutcome::Converged), "{shrunk:?}");
        }

        // A kernel member of a kernel-forwarded hardware fabric converges on an unseeded fake: a
        // pass creates its root host-port dpni before the switch pass resolves it, and the
        // re-run plans nothing (house rule 6 fixpoint; bead dpaa2-controlplane-6pd).
        #[test]
        fn hw_fabric_kernel_member_converges_end_to_end_on_a_fresh_board() {
            let intent = kernel_member_intent();
            let c =
                compile(&intent, &ref_inventory(16)).expect("the kernel-member intent compiles");
            let snapshot = FakeBackend::new().with_inventory(ref_inventory(16));
            let (refused, _drift, _switches) = plan_admission(
                &c.plan,
                &Run::new(&snapshot, &snapshot, FakeBackend::DEFAULT_ROOT),
            )
            .unwrap();
            // Headroom only, the V-ROLLBACK-1 operator staging: draw + 1 free DPL-born rows per pool family.
            let mut mc = FakeBackend::new().with_inventory(ref_inventory(16));
            let mut ordinal = 1000;
            for (&family, &draw) in &refused.draw.pool {
                for _ in 0..=draw {
                    mc = mc.with_pool_object(
                        FakeBackend::DEFAULT_ROOT,
                        ObservedPoolObject {
                            object: ObjectRef::new(family, ordinal),
                            label: RawLabel::from(""),
                            plugged: true,
                            drawn: false,
                        },
                    );
                    ordinal += 1;
                }
            }
            all_ensure_passes(&intent, &c, &mc);
            let dpnis = mc.observe_pool(None, Family::Dpni).unwrap();
            assert!(
                dpnis.iter().any(|r| r.label.as_str() == "lan" && r.plugged),
                "the kernel's host-port dpni is created and plugged: {dpnis:?}"
            );
            let audit = mc.audit();
            assert_eq!(
                audit
                    .iter()
                    .filter(|e| e.starts_with("connect_switch_port:"))
                    .count(),
                2,
                "both fabric edges connect: {audit:?}"
            );

            let (before, created) = (mc.audit().len(), mc.created_cfgs().len());
            all_ensure_passes(&intent, &c, &mc);
            assert_eq!(
                mc.audit().len(),
                before,
                "the re-run dispatches nothing: {:?}",
                mc.audit()
            );
            assert_eq!(mc.created_cfgs().len(), created, "no dpni is re-created");
        }

        /// A kernel-forwarded software fabric with two member tenants: the kernel holds one
        /// `br`-labelled wire dpni per member peer, so root carries two same-label dpnis (bead
        /// dpaa2-controlplane-chn).
        pub(super) fn two_member_software_fabric_intent() -> Intent {
            let member = |n: &str| Tenant {
                name: n.into(),
                dataplane: Dataplane::UserspacePoll,
                max_cores: 4,
                isolation: Isolation::Isolated,
                renamed: None,
                priority: None,
            };
            let br = Fabric {
                name: "br".into(),
                switching: Switching::Software,
                forwarded_by: KERNEL.into(),
                members: vec![Member::Tenant("a".into()), Member::Tenant("b".into())],
                mac_table_size: None,
                renamed: None,
            };
            Intent {
                tenants: vec![kernel_tenant(16), member("a"), member("b")],
                fabrics: vec![br],
                ..Intent::empty()
            }
        }

        // Each software-fabric wire pairs a distinct root forwarder row with its member's row,
        // and the re-run plans nothing (house rule 6 fixpoint; bead dpaa2-controlplane-chn).
        #[test]
        fn sw_fabric_two_members_pair_distinct_rows_and_rerun_is_a_fixpoint() {
            let intent = two_member_software_fabric_intent();
            let c =
                compile(&intent, &ref_inventory(16)).expect("the software-fabric intent compiles");
            // Preconditions: two `br` dpnis in root, each the forwarder end of its own wire edge.
            let root_br: Vec<_> = c
                .plan
                .objects
                .iter()
                .filter(|o| {
                    o.key().family == Family::Dpni
                        && o.container() == &Container::Root
                        && o.label().as_str() == "br"
                })
                .map(|o| o.key().clone())
                .collect();
            assert_eq!(
                root_br.len(),
                2,
                "two same-label dpnis in root: {root_br:?}"
            );
            let forwarder_ends: Vec<_> = c
                .plan
                .edges
                .iter()
                .filter_map(dpaa2_api::intent::compiled::Edge::link_edge_dpnis)
                .map(|(a, _)| a.clone())
                .collect();
            assert_eq!(
                forwarder_ends, root_br,
                "each root `br` dpni ends its own wire edge"
            );

            let snapshot = FakeBackend::new().with_inventory(ref_inventory(16));
            let (refused, _drift, _switches) = plan_admission(
                &c.plan,
                &Run::new(&snapshot, &snapshot, FakeBackend::DEFAULT_ROOT),
            )
            .unwrap();
            // Headroom only, the V-ROLLBACK-1 operator staging: draw + 1 free DPL-born rows per pool family.
            let mut mc = FakeBackend::new().with_inventory(ref_inventory(16));
            let mut ordinal = 1000;
            for (&family, &draw) in &refused.draw.pool {
                for _ in 0..=draw {
                    mc = mc.with_pool_object(
                        FakeBackend::DEFAULT_ROOT,
                        ObservedPoolObject {
                            object: ObjectRef::new(family, ordinal),
                            label: RawLabel::from(""),
                            plugged: true,
                            drawn: false,
                        },
                    );
                    ordinal += 1;
                }
            }
            all_ensure_passes(&intent, &c, &mc);
            // Each member's `br` row is wired to a distinct root `br` row, and back.
            let mut root_peers = Vec::new();
            for &id in mc.observe_containers().unwrap().keys() {
                for r in mc.observe_pool(Some(id), Family::Dpni).unwrap() {
                    let member = DpniId::new(r.object.ordinal());
                    let peer = mc
                        .dprc_get_connection(member)
                        .unwrap()
                        .expect("member wired");
                    assert_eq!(
                        mc.dprc_get_connection(DpniId::new(peer.ordinal())).unwrap(),
                        Some(r.object),
                        "the wire is symmetric"
                    );
                    root_peers.push(peer);
                }
            }
            root_peers.sort();
            root_peers.dedup();
            assert_eq!(
                root_peers.len(),
                2,
                "two distinct root rows: {root_peers:?}"
            );

            // The fake never synthesizes the VFIO bind read-back; script it as run 1 dispatched it.
            let mc = super::matrix::with_board_only_read_backs(&c, mc);
            let (before, created) = (mc.audit().len(), mc.created_cfgs().len());
            all_ensure_passes(&intent, &c, &mc);
            assert_eq!(
                mc.audit().len(),
                before,
                "the re-run dispatches nothing: {:?}",
                mc.audit()
            );
            assert_eq!(mc.created_cfgs().len(), created, "no dpni is re-created");
            let rows = plan_links(&c.plan, &Run::new(&mc, &mc, FakeBackend::DEFAULT_ROOT))
                .expect("the dry-run plans the converged board");
            assert!(
                !rows
                    .iter()
                    .any(|r| matches!(r.action, LinkDryRunAction::Held(_))),
                "the dry-run refuses no link: {rows:?}"
            );
        }
    }

    /// The shared-uplink pass driven through the in-memory fake (dpdmux-typestate task 4.2): the
    /// fresh-board order, the converged fixpoint, typed drift and unobservable outcomes, the allow
    /// gate, and the endpoint teardown through the dpni destroy path.
    mod demuxed {
        use std::collections::BTreeMap;

        use dpaa2_api::contract::fake::FakeBackend;
        use dpaa2_api::contract::{DpdmuxDetail, DpdmuxIfDetail, DpswIfFace};
        use dpaa2_api::core::model::{DpmacId, MacMode, ObjectRef};
        use dpaa2_api::families::dpdmux::{Method, Refusal};
        use dpaa2_api::families::dpsw::CounterReadout;
        use dpaa2_api::intent::refuse::{Compiled, compile};
        use dpaa2_api::intent::{
            Dataplane, Intent, Isolation, Port, SharedUplink, Tenant, TenantRef, kernel_tenant,
        };
        use dpaa2_api::testkit::ref_inventory;

        use super::*;

        const DEMUX: ObjectRef = ObjectRef::new(Family::Dpdmux, 950);

        fn disruptive() -> ConvergeConfig {
            ConvergeConfig {
                allow: Class::Disruptive,
                ..ConvergeConfig::default()
            }
        }

        /// The `derive.rs` kernel-steered fixture: the kernel steers `up0` over dpmac.7 for
        /// itself and the `vpp` poll-mode tenant, so the demux lives in root.
        fn compiled_shared() -> Compiled {
            let vpp = Tenant {
                name: "vpp".into(),
                dataplane: Dataplane::UserspacePoll,
                max_cores: 8,
                isolation: Isolation::Isolated,
                renamed: None,
                priority: None,
            };
            let p7 = Port {
                name: "p7".into(),
                dpmac: DpmacId::new(7),
                rate: 10_000,
                tenant: TenantRef::Kernel,
                mac: None,
                mac_mode: MacMode::default(),
                renamed: None,
            };
            let up0 = SharedUplink {
                name: "up0".into(),
                steered_by: KERNEL.into(),
                uplink: "p7".into(),
                consumers: vec![KERNEL.into(), "vpp".into()],
                renamed: None,
            };
            let intent = Intent {
                tenants: vec![kernel_tenant(16), vpp],
                ports: vec![p7],
                shared_uplinks: vec![up0],
                ..Intent::empty()
            };
            compile(&intent, &ref_inventory(16)).expect("the shared-uplink intent compiles")
        }

        /// The board a demux create reads: the vpp child populated and the kernel's root
        /// downlink dpni created by the link pass, the root pools NOT grown (so the companion is missing).
        fn with_consumers(c: &Compiled) -> FakeBackend {
            let mc = FakeBackend::new().with_inventory(ref_inventory(16));
            converge_containers(
                &c.plan,
                &Run::new(&mc, &mc, FakeBackend::DEFAULT_ROOT),
                disruptive(),
            )
            .expect("containers");
            converge_population(
                &c.plan,
                &Run::new(&mc, &mc, FakeBackend::DEFAULT_ROOT),
                disruptive(),
            )
            .expect("population");
            converge_links(
                &c.plan,
                &Run::new(&mc, &mc, FakeBackend::DEFAULT_ROOT),
                disruptive(),
            )
            .expect("links");
            mc
        }

        fn demux_obj(c: &Compiled) -> &PlannedObject {
            c.plan
                .objects
                .iter()
                .find(|o| o.key().family == Family::Dpdmux)
                .expect("the up0 demux is planned")
        }

        pub(super) fn demux_cfg(c: &Compiled) -> DpdmuxCfg {
            match demux_obj(c).attributes() {
                Attributes::Dpdmux { cfg } => *cfg,
                other => panic!("not a dpdmux: {other:?}"),
            }
        }

        /// The planned `(ifx, peer)` pairs resolved against the board, through the pass's own resolver.
        pub(super) fn peers(c: &Compiled, mc: &FakeBackend) -> Vec<(u32, ObjectRef)> {
            let children: BTreeMap<ConstructName, DprcId> = mc
                .observe_containers()
                .unwrap()
                .iter()
                .map(|(&id, cont)| (cont.label.clone(), id))
                .collect();
            let run = Run::new(mc, mc, FakeBackend::DEFAULT_ROOT);
            let cache = LinkPoolCache::new(&run);
            switch_edges(&c.plan, demux_obj(c).key())
                .iter()
                .map(|(ifx, far)| {
                    (
                        *ifx,
                        resolve_switch_peer(&c.plan, &cache, &children, far)
                            .unwrap()
                            .unwrap(),
                    )
                })
                .collect()
        }

        /// A pinned-board read-back of a plugged demux of `cfg` with interfaces `0..=num_ifs` faced per `peers`.
        pub(super) fn detail_of(cfg: &DpdmuxCfg, peers: &[(u32, ObjectRef)]) -> DpdmuxDetail {
            let peers: BTreeMap<u32, ObjectRef> = peers.iter().copied().collect();
            DpdmuxDetail {
                id: Some(DEMUX.ordinal()),
                plugged: Some(true),
                options: None,
                method: Some(cfg.method),
                manip: None,
                num_ifs: Some(cfg.num_ifs),
                default_if: Some(cfg.default_if),
                mem_size: None,
                max_dmat_entries: None,
                max_mc_groups: None,
                max_vlan_ids: None,
                custom_key_size: None,
                ifaces: (0..=cfg.num_ifs)
                    .map(|ifx| {
                        let face = peers
                            .get(&ifx)
                            .map_or(DpswIfFace::Disconnected, |&p| DpswIfFace::Connected(p));
                        let read = DpdmuxIfDetail {
                            face,
                            link: None,
                            max_frame_length: None,
                            counters: CounterReadout::new(vec![]),
                        };
                        (ifx, read)
                    })
                    .collect(),
            }
        }

        /// Seeds a present `up0` demux in root reading back `detail`.
        fn with_demux(mc: FakeBackend, detail: DpdmuxDetail) -> FakeBackend {
            mc.with_pool_object(
                FakeBackend::DEFAULT_ROOT,
                ObservedPoolObject {
                    object: DEMUX,
                    label: RawLabel::from("up0"),
                    plugged: true,
                    drawn: false,
                },
            )
            .with_dpdmux_detail(DEMUX, detail)
        }

        fn root_dpmcps(mc: &FakeBackend) -> Vec<ObservedPoolObject> {
            mc.observe_pool(None, Family::Dpmcp).unwrap()
        }

        fn mutations(mc: &FakeBackend) -> Vec<String> {
            mc.audit()
                .into_iter()
                .filter(|e| {
                    [
                        "create_dpdmux:",
                        "connect_demux_port:",
                        "plug_dpdmux:",
                        "destroy:",
                        "unbind:",
                    ]
                    .iter()
                    .any(|verb| e.starts_with(verb))
                })
                .collect()
        }

        // The dpdmux dispatch row is Execute (dpdmux-typestate task 7.1), so the ensure path
        // reaches `converge_demuxes` instead of refusing the whole intent.
        #[test]
        fn reify_guard_admits_the_shared_uplink_plan() {
            assert!(reify_guard(&compiled_shared().plan).is_ok());
        }

        // Scenario "A pool-tight container refuses the shared-uplink honestly" (capacity-census delta, DPDMUX-I5).
        #[test]
        fn a_pool_tight_root_refuses_the_demux_companion_naming_dpmcp() {
            let c = compiled_shared();
            let mut mc = FakeBackend::new().with_inventory(ref_inventory(16));
            let seed = |family: Family, n: i64, label: &ConstructName, mc: FakeBackend| {
                (0..u32::try_from(n).unwrap()).fold(mc, |mc, ord| {
                    let row = ObservedPoolObject {
                        object: ObjectRef::new(family, ord),
                        label: RawLabel::from(label.as_str()),
                        plugged: true,
                        drawn: true,
                    };
                    mc.with_pool_object(FakeBackend::DEFAULT_ROOT, row)
                })
            };
            for family in POOL_TRIO {
                let req = derived_requirement(&c.plan, &Container::Root, family);
                let n = if family == PoolFamily::Dpmcp {
                    req - 1
                } else {
                    req
                };
                let label = root_family_label(&c.plan, family.family());
                mc = seed(family.family(), n, &label, mc);
            }
            let seats = derived_seats(&c.plan, &Container::Root);
            mc = seed(Family::Dpio, seats, &ConstructName::from(KERNEL), mc);

            let (admission, _drift, _switches) =
                plan_admission(&c.plan, &Run::new(&mc, &mc, FakeBackend::DEFAULT_ROOT)).unwrap();
            assert_eq!(
                admission.verdict,
                Err(vec![AdmissionRefusal::Pool {
                    family: Family::Dpmcp,
                    draw: 1,
                    headroom: 0,
                }])
            );
            assert_eq!(admission.draw.pool.get(&Family::Dpmcp), Some(&1));
            assert!(mc.audit().is_empty(), "no verb reached the board");
        }

        // A shared-uplink intent on a board whose bp row reads `free`; nothing is grown or created yet.
        fn fresh_board_with_bp_free(free: i64) -> FakeBackend {
            let mut inv = ref_inventory(16);
            inv.ceilings.insert(Family::Dpbp, Ceiling::Counted(free));
            FakeBackend::new().with_inventory(inv)
        }

        fn observed_children(mc: &FakeBackend) -> BTreeMap<ConstructName, DprcId> {
            mc.observe_containers()
                .unwrap()
                .iter()
                .map(|(&id, cont)| (cont.label.clone(), id))
                .collect()
        }

        /// Each fabric-facing dpni's row as the switch and demux passes resolve it, edge by edge.
        pub(super) fn fabric_pass(
            c: &Compiled,
            mc: &FakeBackend,
        ) -> BTreeMap<ObjectKey, ObjectRef> {
            let children = observed_children(mc);
            let run = Run::new(mc, mc, FakeBackend::DEFAULT_ROOT);
            let cache = LinkPoolCache::new(&run);
            let mut pass = BTreeMap::new();
            for mux in c.plan.objects.iter().filter(|o| {
                matches!(
                    o.attributes(),
                    Attributes::Dpdmux { .. } | Attributes::Dpsw { .. }
                )
            }) {
                for (_, far) in switch_edges(&c.plan, mux.key()) {
                    if let AttachPoint::Object { key, .. } = &far
                        && let Ok(Ok(row)) = resolve_switch_peer(&c.plan, &cache, &children, &far)
                    {
                        pass.insert(key.clone(), row);
                    }
                }
            }
            pass
        }

        /// The same rows re-derived from `match_board` restricted to (dpni, container): every
        /// dpni row of each container holding a fabric end, against the ends planned there.
        pub(super) fn fabric_relation(
            c: &Compiled,
            mc: &FakeBackend,
        ) -> BTreeMap<ObjectKey, ObjectRef> {
            use dpaa2_api::plan::matcher::{
                BoardObject, ConfigFacet, Handle, MatchObject, MatchVerdict, match_board,
            };
            let children = observed_children(mc);
            let ends = fabric_dpnis(&c.plan);
            let mut relation = BTreeMap::new();
            let containers: BTreeSet<&Container> = ends.iter().map(|e| e.container()).collect();
            for container in containers {
                let Some(id) = link_container_id(FakeBackend::DEFAULT_ROOT, container, &children)
                else {
                    continue;
                };
                let board: BTreeSet<BoardObject> = mc
                    .observe_pool(
                        link_observe_scope(FakeBackend::DEFAULT_ROOT, id),
                        Family::Dpni,
                    )
                    .unwrap()
                    .into_iter()
                    .map(|r| BoardObject {
                        family: Family::Dpni,
                        handle: Handle::new(r.object.ordinal()),
                        label: Some(ConstructName::from(r.label.as_str())),
                        container: container.clone(),
                        anchor: BTreeSet::new(),
                        peer: None,
                        config: ConfigFacet::Anchored,
                    })
                    .collect();
                let here: Vec<&&PlannedObject> =
                    ends.iter().filter(|e| e.container() == container).collect();
                let compiled: BTreeSet<MatchObject> = (0u32..)
                    .zip(&here)
                    .map(|(row, end)| MatchObject {
                        family: Family::Dpni,
                        name: end.label().clone(),
                        row,
                        container: container.clone(),
                        anchor: BTreeSet::new(),
                        peer: None,
                        config: ConfigFacet::Anchored,
                        from: None,
                    })
                    .collect();
                let MatchVerdict::Ok(verdict) = match_board(&board, &compiled) else {
                    panic!("pool rows carry one facet, so a lone label never refuses");
                };
                for p in verdict.pairs {
                    let end = here[usize::try_from(p.compiled.row).unwrap()];
                    relation.insert(
                        end.key().clone(),
                        ObjectRef::new(Family::Dpni, p.handle.into_inner()),
                    );
                }
            }
            relation
        }

        /// The dpdmux row `match_board` pairs with `up0` over every root dpdmux row.
        fn demux_relation(mc: &FakeBackend) -> Option<ObjectRef> {
            use dpaa2_api::plan::matcher::{
                BoardObject, ConfigFacet, Handle, MatchObject, MatchVerdict, match_board,
            };
            let board: BTreeSet<BoardObject> = mc
                .observe_pool(None, Family::Dpdmux)
                .unwrap()
                .into_iter()
                .map(|r| BoardObject {
                    family: Family::Dpdmux,
                    handle: Handle::new(r.object.ordinal()),
                    label: Some(ConstructName::from(r.label.as_str())),
                    container: Container::Root,
                    anchor: BTreeSet::new(),
                    peer: None,
                    config: ConfigFacet::Anchored,
                })
                .collect();
            let compiled = BTreeSet::from([MatchObject {
                family: Family::Dpdmux,
                name: ConstructName::from("up0"),
                row: 0,
                container: Container::Root,
                anchor: BTreeSet::new(),
                peer: None,
                config: ConfigFacet::Anchored,
                from: None,
            }]);
            let MatchVerdict::Ok(verdict) = match_board(&board, &compiled) else {
                panic!("a lone up0 row never refuses");
            };
            verdict
                .pairs
                .first()
                .map(|p| ObjectRef::new(Family::Dpdmux, p.handle.into_inner()))
        }

        /// The demux-pass conformance twin (design D6 item 3; matcher-unification; D5 rows
        /// 11, 16): beside a foreign root dpdmux row of lower handle, the pass's present demux
        /// and each consumer dpni it faces equal `match_board`'s verdict restricted to the
        /// family and container, re-derived from the board rows (house rule 6).
        #[test]
        fn demux_pass_resolution_is_the_relation_restricted() {
            let c = compiled_shared();
            let mc = with_consumers(&c);
            converge_pools(
                &c.plan,
                &Run::new(&mc, &mc, FakeBackend::DEFAULT_ROOT),
                disruptive(),
                PoolPass::Grow,
            )
            .expect("root pools");
            let peers = peers(&c, &mc);
            let mc = with_demux(mc, detail_of(&demux_cfg(&c), &peers)).with_pool_object(
                FakeBackend::DEFAULT_ROOT,
                ObservedPoolObject {
                    object: ObjectRef::new(Family::Dpdmux, 1),
                    label: RawLabel::from("other"),
                    plugged: true,
                    drawn: false,
                },
            );

            let fabric = fabric_pass(&c, &mc);
            assert_eq!(fabric.len(), 2, "both consumer dpnis resolve: {fabric:?}");
            assert_eq!(fabric, fabric_relation(&c, &mc));
            let run = Run::new(&mc, &mc, FakeBackend::DEFAULT_ROOT);
            let cache = LinkPoolCache::new(&run);
            let consumers = root_fabric_dpnis(&c.plan);
            assert!(
                !root_fabric_dpnis_pending(&cache, &c.plan, &observed_children(&mc), &consumers)
                    .unwrap(),
                "the root consumer pairs with its plugged row"
            );
            let work =
                plan_demuxes(&c.plan, &Run::new(&mc, &mc, FakeBackend::DEFAULT_ROOT)).unwrap();
            let [
                DemuxWork {
                    verdict: DemuxVerdict::Judged { present, .. },
                    ..
                },
            ] = &work[..]
            else {
                panic!("the lone demux is judged");
            };
            assert_eq!(*present, demux_relation(&mc));
            assert_eq!(*present, Some(DEMUX));
        }

        /// D5 row 16 (design D4; matcher-unification): two root dpdmux rows labelled `up0`
        /// refuse at match naming both rows, whatever their configs, and the pass dispatches
        /// nothing.
        #[test]
        fn duplicate_label_demuxes_refuse_naming_both_rows() {
            let c = compiled_shared();
            let mc = with_consumers(&c);
            converge_pools(
                &c.plan,
                &Run::new(&mc, &mc, FakeBackend::DEFAULT_ROOT),
                disruptive(),
                PoolPass::Grow,
            )
            .expect("root pools");
            let peers = peers(&c, &mc);
            let twin = ObjectRef::new(Family::Dpdmux, 951);
            let mc = with_demux(mc, detail_of(&demux_cfg(&c), &peers))
                .with_pool_object(
                    FakeBackend::DEFAULT_ROOT,
                    ObservedPoolObject {
                        object: twin,
                        label: RawLabel::from("up0"),
                        plugged: true,
                        drawn: false,
                    },
                )
                .with_dpdmux_detail(twin, detail_of(&demux_cfg(&c), &peers));

            let Err(Error::Config(text)) =
                plan_demuxes(&c.plan, &Run::new(&mc, &mc, FakeBackend::DEFAULT_ROOT))
            else {
                panic!("a duplicate label refuses at match");
            };
            assert!(
                text.contains("dpdmux `up0`") && text.contains("dpdmux.950, dpdmux.951"),
                "the refusal names both rows: {text}"
            );
            assert!(
                converge_demuxes(
                    &c.plan,
                    &Run::new(&mc, &mc, FakeBackend::DEFAULT_ROOT),
                    disruptive()
                )
                .is_err()
            );
            assert!(mutations(&mc).is_empty(), "{:?}", mc.audit());
        }

        // Fresh board, consumers unobserved: plan_demuxes previews the demux pending, admission still prices it on the bp row (V-DPDMUX-3 rev 1).
        #[test]
        fn a_fresh_board_prices_the_pending_demux_on_the_bp_row() {
            let c = compiled_shared();
            let mc = fresh_board_with_bp_free(63);
            let work = plan_demuxes(&c.plan, &Run::new(&mc, &mc, FakeBackend::DEFAULT_ROOT))
                .expect("the preview waits, never errs");
            let [
                DemuxWork {
                    verdict: DemuxVerdict::Pending(p),
                    ..
                },
            ] = &work[..]
            else {
                panic!("the verdict authority waits on consumers");
            };
            assert_eq!(
                (p.family, p.waits_on.as_str()),
                (Family::Dpni, "up0"),
                "it waits on the kernel's root downlink dpni"
            );
            let (admission, _drift, _switches) =
                plan_admission(&c.plan, &Run::new(&mc, &mc, FakeBackend::DEFAULT_ROOT)).unwrap();
            let dpbp = admission.draw.pool.get(&Family::Dpbp).copied().unwrap_or(0);
            // Root grow + the demux + the unobserved vpp child's 2 dpbp creates (V-ROLLBACK-1 rev 6).
            assert_eq!(
                admission.draw.global.get(&Family::Dpbp),
                Some(&(dpbp + 1 + 2))
            );
            assert!(mc.audit().is_empty(), "no verb reached the board");
        }

        // The pass-ordering interlock: the demux pass run without its creator passes fails loud, dispatching nothing (bead dpaa2-controlplane-eim).
        #[test]
        fn converging_demuxes_without_the_creator_passes_errs_loud() {
            let c = compiled_shared();
            let mc = FakeBackend::new().with_inventory(ref_inventory(16));
            let err = converge_demuxes(
                &c.plan,
                &Run::new(&mc, &mc, FakeBackend::DEFAULT_ROOT),
                disruptive(),
            )
            .expect_err("a pending row at converge is a creator bug");
            assert_eq!(
                err.to_string(),
                "backend failure: planned peer `up0` (kernel/dpni/1) is not yet created in its container"
            );
            assert!(mc.audit().is_empty(), "no verb reached the board");
        }

        // The bp row at 1 cannot cover the dpbp grow, the demux, and the vpp child's 2 dpbp creates: refused naming the bp row with the summed draw.
        #[test]
        fn an_exhausted_bp_row_refuses_the_fresh_board_demux_with_the_summed_draw() {
            let c = compiled_shared();
            let mc = fresh_board_with_bp_free(1);
            let (admission, _drift, _switches) =
                plan_admission(&c.plan, &Run::new(&mc, &mc, FakeBackend::DEFAULT_ROOT)).unwrap();
            assert_eq!(admission.draw.pool.get(&Family::Dpbp), Some(&1));
            let refused = AdmissionRefusal::GlobalPool {
                family: Family::Dpbp,
                draw: 4,
                headroom: 1,
            };
            assert!(admission.verdict.as_ref().unwrap_err().contains(&refused));
            assert!(mc.audit().is_empty(), "no verb reached the board");
        }

        // A drained bp row leaves no root dpbp grow, so the demux and the vpp child's 2 dpbp creates draw it: the global row still renders, refused.
        #[test]
        fn a_demux_only_bp_draw_renders_its_global_row_refused() {
            let c = compiled_shared();
            let mc = fresh_board_with_bp_free(0);
            let (admission, _drift, _switches) =
                plan_admission(&c.plan, &Run::new(&mc, &mc, FakeBackend::DEFAULT_ROOT)).unwrap();
            assert!(!admission.draw.pool.contains_key(&Family::Dpbp));
            let refused = AdmissionRefusal::GlobalPool {
                family: Family::Dpbp,
                draw: 3,
                headroom: 0,
            };
            assert!(admission.verdict.as_ref().unwrap_err().contains(&refused));
        }

        // Scenario: a fresh board plans companion → create → uplink → downlinks → plug, dispatched in that order.
        #[test]
        fn fresh_board_dispatches_companion_create_uplink_downlinks_then_plug() {
            let c = compiled_shared();
            let mc = with_consumers(&c);
            let peers = peers(&c, &mc);
            assert!(root_dpmcps(&mc).is_empty(), "the root pools are not grown");

            assert_eq!(
                converge_demuxes(
                    &c.plan,
                    &Run::new(&mc, &mc, FakeBackend::DEFAULT_ROOT),
                    disruptive()
                )
                .unwrap(),
                DemuxOutcome::Converged
            );

            let companions = root_dpmcps(&mc);
            assert_eq!(companions.len(), 1, "one companion dpmcp: {companions:?}");
            assert_eq!(companions[0].label.as_str(), "up0");
            let created = mc
                .observe_pool(None, Family::Dpdmux)
                .unwrap()
                .into_iter()
                .find(|r| r.label.as_str() == "up0")
                .expect("the up0 demux is created")
                .object;
            assert!(
                companions[0].object.ordinal() < created.ordinal(),
                "the companion is minted before the demux"
            );
            let mut want = vec![format!("create_dpdmux:{created}")];
            want.extend(
                peers
                    .iter()
                    .map(|(ifx, peer)| format!("connect_demux_port:{created}.{ifx}->{peer}")),
            );
            want.push(format!("plug_dpdmux:{created}"));
            assert_eq!(
                mutations(&mc),
                want,
                "create, uplink (0), downlinks in order, then the plug last"
            );
            assert_eq!(peers[0], (0, ObjectRef::new(Family::Dpmac, 7)));
        }

        /// The 8.3 witness intent's shape: an untenanted `p7` on dpmac.7 shared as `wan`, steered
        /// by the kernel for itself and the `remote` poll-mode tenant.
        fn r1_intent() -> Intent {
            let remote = Tenant {
                name: "remote".into(),
                dataplane: Dataplane::UserspacePoll,
                max_cores: 8,
                isolation: Isolation::Isolated,
                renamed: None,
                priority: None,
            };
            let p7 = Port {
                name: "p7".into(),
                dpmac: DpmacId::new(7),
                rate: 10_000,
                tenant: TenantRef::Kernel,
                mac: None,
                mac_mode: MacMode::default(),
                renamed: None,
            };
            let wan = SharedUplink {
                name: "wan".into(),
                steered_by: KERNEL.into(),
                uplink: "p7".into(),
                consumers: vec![KERNEL.into(), "remote".into()],
                renamed: None,
            };
            Intent {
                tenants: vec![kernel_tenant(16), remote],
                ports: vec![p7],
                shared_uplinks: vec![wan],
                ..Intent::empty()
            }
        }

        /// Runs the apply phases in pipeline order up to the demux pass, asserting each converges.
        fn r1_phases_to_demuxes(intent: &Intent, c: &Compiled, mc: &FakeBackend) {
            let (admission, _drift, _switches) =
                plan_admission(&c.plan, &Run::new(mc, mc, FakeBackend::DEFAULT_ROOT)).unwrap();
            assert!(admission.verdict.is_ok(), "{:?}", admission.verdict);
            let grown = converge_pools(
                &c.plan,
                &Run::new(mc, mc, FakeBackend::DEFAULT_ROOT),
                disruptive(),
                PoolPass::Grow,
            )
            .unwrap();
            assert!(matches!(grown, PoolOutcome::Converged), "{grown:?}");
            let desired = c.desired_topology_root(intent);
            assert_eq!(
                ensure(
                    &desired,
                    &Run::new(mc, mc, FakeBackend::DEFAULT_ROOT),
                    disruptive()
                )
                .unwrap(),
                Outcome::Converged
            );
            assert_eq!(
                converge_containers(
                    &c.plan,
                    &Run::new(mc, mc, FakeBackend::DEFAULT_ROOT),
                    disruptive()
                )
                .unwrap(),
                ContainerOutcome::Converged
            );
            assert_eq!(
                converge_population(
                    &c.plan,
                    &Run::new(mc, mc, FakeBackend::DEFAULT_ROOT),
                    disruptive()
                )
                .unwrap(),
                PopulationOutcome::Converged
            );
            assert_eq!(
                converge_links(
                    &c.plan,
                    &Run::new(mc, mc, FakeBackend::DEFAULT_ROOT),
                    disruptive()
                )
                .unwrap(),
                LinkOutcome::Converged
            );
            assert_eq!(
                converge_switches(
                    &c.plan,
                    &Run::new(mc, mc, FakeBackend::DEFAULT_ROOT),
                    disruptive()
                )
                .unwrap(),
                SwitchOutcome::Converged
            );
        }

        // R1 offline pre-check (dpdmux-typestate design D9): the full shared-uplink intent converges
        // end to end on a fresh fake, the engine creating the kernel downlink dpni, and re-plans nothing.
        #[test]
        fn r1_shared_uplink_intent_converges_end_to_end_on_a_fresh_board() {
            let intent = r1_intent();
            let c = compile(&intent, &ref_inventory(16)).expect("the R1 intent compiles");
            let snapshot = FakeBackend::new().with_inventory(ref_inventory(16));
            let (refused, _drift, _switches) = plan_admission(
                &c.plan,
                &Run::new(&snapshot, &snapshot, FakeBackend::DEFAULT_ROOT),
            )
            .unwrap();
            // Headroom only, the V-ROLLBACK-1 operator staging: draw + 1 free DPL-born rows per pool family.
            let mut mc = FakeBackend::new().with_inventory(ref_inventory(16));
            let mut ordinal = 1000;
            for (&family, &draw) in &refused.draw.pool {
                for _ in 0..=draw {
                    mc = mc.with_pool_object(
                        FakeBackend::DEFAULT_ROOT,
                        ObservedPoolObject {
                            object: ObjectRef::new(family, ordinal),
                            label: RawLabel::from(""),
                            plugged: true,
                            drawn: false,
                        },
                    );
                    ordinal += 1;
                }
            }
            r1_phases_to_demuxes(&intent, &c, &mc);
            let wan = mc.observe_pool(None, Family::Dpni).unwrap();
            assert!(
                wan.iter().any(|r| r.label.as_str() == "wan" && r.plugged),
                "the link pass created and plugged the kernel downlink dpni: {wan:?}"
            );

            let run = Run::new(&mc, &mc, FakeBackend::DEFAULT_ROOT);
            let work = plan_demuxes(&c.plan, &run).expect("every consumer dpni exists");
            let DemuxVerdict::Judged {
                present: None,
                plan: MuxPlan::Steps(steps),
            } = &work[0].verdict
            else {
                panic!("a fresh create is planned");
            };
            let kinds: Vec<&str> = steps
                .iter()
                .map(|s| match s {
                    MuxStep::CreateCompanion { .. } => "companion",
                    MuxStep::CreateDemux { .. } => "create",
                    MuxStep::ConnectUplink { .. } => "uplink",
                    MuxStep::ConnectDownlink { .. } => "downlink",
                    MuxStep::DestroyEndpoint { .. } => "destroy",
                    MuxStep::PlugDemux { .. } => "plug",
                })
                .collect();
            // The pool grow already minted the companion: the root dpmcp census counts the demux's draw (DPDMUX-I6).
            assert_eq!(kinds, ["create", "uplink", "downlink", "downlink", "plug"]);
            assert_eq!(
                converge_demuxes(&c.plan, &run, disruptive()).unwrap(),
                DemuxOutcome::Converged
            );
            let verbs: Vec<String> = mutations(&mc)
                .iter()
                .map(|e| e.split(':').next().unwrap_or_default().to_owned())
                .collect();
            assert_eq!(
                verbs,
                [
                    "create_dpdmux",
                    "connect_demux_port",
                    "connect_demux_port",
                    "connect_demux_port",
                    "plug_dpdmux"
                ]
            );

            let created = mc
                .observe_pool(None, Family::Dpdmux)
                .unwrap()
                .into_iter()
                .find(|r| r.label.as_str() == "wan")
                .expect("the wan demux is created")
                .object;
            // The fake synthesizes no demux or VFIO read-back, so the re-run scripts what the dispatch did.
            let read_back = detail_of(&demux_cfg(&c), &peers(&c, &mc));
            let child = *mc.observe_containers().unwrap().keys().next().unwrap();
            let mc = mc.with_dpdmux_detail(created, read_back).with_bound_dprc(
                child,
                dpaa2_api::families::pool_lifecycle::RawDriver::from("vfio-fsl-mc"),
            );
            let (audit, dpnis) = (mc.audit().len(), mc.created_cfgs().len());
            r1_phases_to_demuxes(&intent, &c, &mc);
            let again =
                plan_demuxes(&c.plan, &Run::new(&mc, &mc, FakeBackend::DEFAULT_ROOT)).unwrap();
            assert!(matches!(
                &again[0].verdict,
                DemuxVerdict::Judged { plan, .. } if plan.is_converged()
            ));
            assert_eq!(
                mc.audit().len(),
                audit,
                "the re-run dispatches nothing: {:?}",
                mc.audit()
            );
            assert_eq!(mc.created_cfgs().len(), dpnis, "no dpni is re-created");
        }

        // Scenario: idempotent re-run — the converged read-back dispatches nothing (house rule 6 fixpoint).
        #[test]
        fn converged_read_back_dispatches_nothing() {
            let c = compiled_shared();
            let mc = with_consumers(&c);
            converge_pools(
                &c.plan,
                &Run::new(&mc, &mc, FakeBackend::DEFAULT_ROOT),
                disruptive(),
                PoolPass::Grow,
            )
            .expect("root pools");
            let peers = peers(&c, &mc);
            let mc = with_demux(mc, detail_of(&demux_cfg(&c), &peers));
            let dpmcps = root_dpmcps(&mc).len();

            let work =
                plan_demuxes(&c.plan, &Run::new(&mc, &mc, FakeBackend::DEFAULT_ROOT)).unwrap();
            assert!(matches!(
                &work[0].verdict,
                DemuxVerdict::Judged { present: Some(DEMUX), plan } if plan.is_converged()
            ));
            assert_eq!(
                pending_demux_creates(&c.plan, &Run::new(&mc, &mc, FakeBackend::DEFAULT_ROOT))
                    .unwrap(),
                0,
                "admission fixpoint"
            );
            assert_eq!(
                converge_demuxes(
                    &c.plan,
                    &Run::new(&mc, &mc, FakeBackend::DEFAULT_ROOT),
                    disruptive()
                )
                .unwrap(),
                DemuxOutcome::Converged
            );
            assert!(mutations(&mc).is_empty(), "{:?}", mc.audit());
            assert_eq!(root_dpmcps(&mc).len(), dpmcps, "no companion minted");
        }

        // Level-triggered plug (DPRC-I2): a converged demux read back unplugged plans and dispatches the plug alone, then re-plans nothing.
        #[test]
        fn an_unplugged_converged_demux_dispatches_the_plug_alone() {
            let c = compiled_shared();
            let mc = with_consumers(&c);
            converge_pools(
                &c.plan,
                &Run::new(&mc, &mc, FakeBackend::DEFAULT_ROOT),
                disruptive(),
                PoolPass::Grow,
            )
            .expect("root pools");
            let peers = peers(&c, &mc);
            let mut unplugged = detail_of(&demux_cfg(&c), &peers);
            unplugged.plugged = Some(false);
            let mc = with_demux(mc, unplugged);

            let work =
                plan_demuxes(&c.plan, &Run::new(&mc, &mc, FakeBackend::DEFAULT_ROOT)).unwrap();
            assert!(matches!(
                &work[0].verdict,
                DemuxVerdict::Judged { plan: MuxPlan::Steps(steps), .. }
                    if steps == &[MuxStep::PlugDemux { container: FakeBackend::DEFAULT_ROOT }]
            ));
            assert_eq!(
                converge_demuxes(
                    &c.plan,
                    &Run::new(&mc, &mc, FakeBackend::DEFAULT_ROOT),
                    disruptive()
                )
                .unwrap(),
                DemuxOutcome::Converged
            );
            assert_eq!(mutations(&mc), vec![format!("plug_dpdmux:{DEMUX}")]);
            let again =
                plan_demuxes(&c.plan, &Run::new(&mc, &mc, FakeBackend::DEFAULT_ROOT)).unwrap();
            assert!(matches!(
                &again[0].verdict,
                DemuxVerdict::Judged { plan, .. } if plan.is_converged()
            ));
        }

        // An undeclared managed-labelled root demux is unbound then destroyed; the declared `up0` stays (DPDMUX-I7 read-back verdict).
        #[test]
        fn prune_tears_down_an_undeclared_demux_unbind_before_destroy() {
            let c = compiled_shared();
            let mc = with_consumers(&c);
            let peers = peers(&c, &mc);
            let ghost = ObjectRef::new(Family::Dpdmux, 951);
            let mc = with_demux(mc, detail_of(&demux_cfg(&c), &peers)).with_pool_object(
                FakeBackend::DEFAULT_ROOT,
                ObservedPoolObject {
                    object: ghost,
                    label: RawLabel::from("ghost"),
                    plugged: true,
                    drawn: false,
                },
            );

            let prune = ConvergeConfig {
                prune: true,
                ..disruptive()
            };
            assert_eq!(
                prune_family(&c.plan, &mc, &mc, prune, Family::Dpdmux, |mc, o| mc
                    .destroy_dpdmux(None, o))
                .unwrap(),
                FamilyPruneOutcome::Pruned {
                    family: Family::Dpdmux,
                    pruned: vec![ghost]
                }
            );
            let audit = mc.audit();
            let at = |entry: &str| audit.iter().position(|e| e == entry);
            let (unbind, destroy) = (at("unbind_current:dpdmux.951"), at("destroy:dpdmux.951"));
            assert!(unbind.is_some() && destroy.is_some(), "{audit:?}");
            assert!(
                unbind < destroy,
                "the kernel unbind precedes the destroy (ADR-0008 §8): {audit:?}"
            );
            let left: Vec<ObjectRef> = mc
                .observe_pool(None, Family::Dpdmux)
                .unwrap()
                .into_iter()
                .map(|r| r.object)
                .collect();
            assert_eq!(left, vec![DEMUX], "the declared demux stays");
        }

        #[test]
        fn demux_prune_without_the_prune_flag_reports_only() {
            let c = compiled_shared();
            let ghost = ObjectRef::new(Family::Dpdmux, 951);
            let mc = FakeBackend::new().with_pool_object(
                FakeBackend::DEFAULT_ROOT,
                ObservedPoolObject {
                    object: ghost,
                    label: RawLabel::from("ghost"),
                    plugged: true,
                    drawn: false,
                },
            );
            let no_prune = ConvergeConfig {
                allow: Class::Disruptive,
                prune: false,
                ..ConvergeConfig::default()
            };
            assert_eq!(
                prune_family(&c.plan, &mc, &mc, no_prune, Family::Dpdmux, |mc, o| mc
                    .destroy_dpdmux(None, o))
                .unwrap(),
                FamilyPruneOutcome::ReportOnly {
                    family: Family::Dpdmux,
                    candidates: vec![ghost]
                }
            );
            assert!(mutations(&mc).is_empty(), "{:?}", mc.audit());
        }

        // DPDMUX-I4: drift refuses typed, never repairs; nothing is dispatched, not even the companion.
        #[test]
        fn immutable_drift_refuses_typed_with_nothing_dispatched() {
            let c = compiled_shared();
            let mc = with_consumers(&c);
            let peers = peers(&c, &mc);
            let drifted = DpdmuxCfg {
                method: Method::CVlan,
                ..demux_cfg(&c)
            };
            let mc = with_demux(mc, detail_of(&drifted, &peers));

            assert_eq!(
                converge_demuxes(
                    &c.plan,
                    &Run::new(&mc, &mc, FakeBackend::DEFAULT_ROOT),
                    disruptive()
                )
                .unwrap(),
                DemuxOutcome::Refused {
                    label: "up0".into(),
                    refusal: MuxRefusal::Drift(Refusal::ImmutableDrift),
                }
            );
            assert!(mutations(&mc).is_empty(), "{:?}", mc.audit());
            assert!(root_dpmcps(&mc).is_empty(), "no companion minted");
        }

        // An unobservable read-back judges nothing: never read as absent, never refused (dpseci-typestate design D9).
        #[test]
        fn unobservable_read_back_judges_nothing() {
            let c = compiled_shared();
            let mc = with_consumers(&c);
            let peers = peers(&c, &mc);
            let mut blind = detail_of(&demux_cfg(&c), &peers);
            blind.method = None;
            let mc = with_demux(mc, blind);

            assert_eq!(
                converge_demuxes(
                    &c.plan,
                    &Run::new(&mc, &mc, FakeBackend::DEFAULT_ROOT),
                    disruptive()
                )
                .unwrap(),
                DemuxOutcome::Unobservable {
                    labels: vec!["up0".into()]
                }
            );
            assert!(mutations(&mc).is_empty(), "{:?}", mc.audit());
            assert!(root_dpmcps(&mc).is_empty(), "no companion minted");
        }

        // ADR-0015 decision 12: the disruptive headline refuses below allow with nothing dispatched.
        #[test]
        fn allow_gate_refuses_below_disruptive_and_changes_nothing() {
            let c = compiled_shared();
            let mc = with_consumers(&c);
            let hitless = ConvergeConfig::default();

            assert_eq!(
                converge_demuxes(
                    &c.plan,
                    &Run::new(&mc, &mc, FakeBackend::DEFAULT_ROOT),
                    hitless
                )
                .unwrap(),
                DemuxOutcome::DisruptionRefused {
                    headline: Class::Disruptive,
                    allowed: Class::Hitless,
                }
            );
            assert!(mutations(&mc).is_empty(), "{:?}", mc.audit());
            assert!(root_dpmcps(&mc).is_empty(), "no companion minted");
        }

        // Scenario: downlink teardown is the endpoint's destruction, through the dpni unbind → destroy path.
        #[test]
        fn a_held_downlink_destroys_its_dpni_through_the_destroy_path() {
            let c = compiled_shared();
            let mc = with_consumers(&c);
            converge_pools(
                &c.plan,
                &Run::new(&mc, &mc, FakeBackend::DEFAULT_ROOT),
                disruptive(),
                PoolPass::Grow,
            )
            .expect("root pools");
            let mut held = peers(&c, &mc);
            held[2].1 = ObjectRef::new(Family::Dpni, 99);
            let mc = with_demux(mc, detail_of(&demux_cfg(&c), &held));

            assert_eq!(
                converge_demuxes(
                    &c.plan,
                    &Run::new(&mc, &mc, FakeBackend::DEFAULT_ROOT),
                    disruptive()
                )
                .unwrap(),
                DemuxOutcome::Converged
            );
            assert_eq!(
                mutations(&mc),
                vec!["unbind:dpni.99".to_owned(), "destroy:dpni.99".to_owned()],
                "unbind precedes destroy (ADR-0008 §8), and no connect this pass"
            );
        }
    }

    /// The standing conformance matrix (bead dpaa2-controlplane-v8n): every derivable intent
    /// shape, `derive.rs` dpni origins (port, link side, attach, wire owner, wire member,
    /// downlink) crossed with tenant placements (root kernel, root restricted-to-kernel, own
    /// child, holder's child), compiles and runs every apply pass in pipeline order on an
    /// unseeded fake staged with pool headroom only, converges refusal-free with each planned
    /// dpni on the board, and re-runs as a fixpoint (house rule 6). A refusal shape refuses
    /// typed, identically on both runs, with no verb dispatched. The perturbed-board runners
    /// `converges_after` and `refuses_after` perturb a converged board between runs, so the
    /// matrix also covers boards where the identity assumption does not hold
    /// (design D6 point 4; matcher-unification).
    ///
    /// Recorded create-without-prune asymmetries (bead dpaa2-controlplane-v8n): the passes
    /// create child dpnis inside declared containers, child demuxes, and same-label surplus
    /// root dpnis, but no prune pass removes a surplus of any of the three, so the matrix
    /// intentionally asserts no prune symmetry for them; it asserts only that a converged
    /// board prunes nothing.
    mod matrix {
        use dpaa2_api::contract::fake::FakeBackend;
        use dpaa2_api::core::model::{DpmacId, LinkType, MacAddr, MacMode, ObjectRef};
        use dpaa2_api::families::pool_lifecycle::RawDriver;
        use dpaa2_api::intent::refuse::{Compiled, compile};
        use dpaa2_api::intent::{
            Crypto, Dataplane, Fabric, Intent, Isolation, Link, Member, Port, SharedUplink,
            Switching, Tenant, TenantRef, kernel_tenant,
        };
        use dpaa2_api::testkit::ref_inventory;

        use super::demuxed::{demux_cfg, detail_of, peers};
        use super::switched::{all_ensure_passes, all_ensure_passes_on};
        use super::*;

        fn tenant(
            name: impl Into<TenantName>,
            dataplane: Dataplane,
            isolation: Isolation,
        ) -> Tenant {
            Tenant {
                name: name.into(),
                dataplane,
                max_cores: 8,
                isolation,
                renamed: None,
                priority: None,
            }
        }

        fn poll(name: impl Into<TenantName>) -> Tenant {
            tenant(name, Dataplane::UserspacePoll, Isolation::Isolated)
        }

        /// A public userspace-poll holder a restricted drawer pools.
        fn holder(name: impl Into<TenantName>) -> Tenant {
            tenant(name, Dataplane::UserspacePoll, Isolation::Public)
        }

        /// A restricted drawer: kernel-netlink in root when it pools the kernel, else
        /// userspace-poll in its holder's child (the dataplane must match the holder).
        fn drawer(name: impl Into<TenantName>, pool: impl Into<TenantName>) -> Tenant {
            let pool = pool.into();
            let dataplane = if pool.is_kernel() {
                Dataplane::KernelNetlink
            } else {
                Dataplane::UserspacePoll
            };
            tenant(name, dataplane, Isolation::Restricted { pool })
        }

        fn port(name: impl Into<ConstructName>, dpmac: u32, owner: impl Into<TenantName>) -> Port {
            Port {
                name: name.into(),
                dpmac: DpmacId::new(dpmac),
                rate: 10_000,
                tenant: TenantRef::from_name(owner.into()),
                mac: None,
                mac_mode: MacMode::Assert,
                renamed: None,
            }
        }

        fn link(
            name: impl Into<ConstructName>,
            a: impl Into<TenantName>,
            b: impl Into<TenantName>,
        ) -> Link {
            Link {
                name: name.into(),
                interface_a: TenantRef::from_name(a.into()),
                interface_b: TenantRef::from_name(b.into()),
                renamed: None,
            }
        }

        fn fabric(
            name: impl Into<ConstructName>,
            switching: Switching,
            by: impl Into<TenantName>,
            members: Vec<Member>,
        ) -> Fabric {
            Fabric {
                name: name.into(),
                switching,
                forwarded_by: by.into(),
                members,
                mac_table_size: (switching == Switching::Hardware).then_some(256),
                renamed: None,
            }
        }

        fn shared(
            name: impl Into<ConstructName>,
            by: impl Into<TenantName>,
            uplink: impl Into<ConstructName>,
            consumers: impl IntoIterator<Item = impl Into<TenantName>>,
        ) -> SharedUplink {
            SharedUplink {
                name: name.into(),
                steered_by: by.into(),
                uplink: uplink.into(),
                consumers: consumers.into_iter().map(Into::into).collect(),
                renamed: None,
            }
        }

        fn t(name: impl Into<TenantName>) -> Member {
            Member::Tenant(name.into())
        }

        fn p(name: impl Into<ConstructName>) -> Member {
            Member::Port(name.into())
        }

        fn f(name: impl Into<ConstructName>) -> Member {
            Member::Fabric(name.into())
        }

        /// The intent corpus, one fixture per shape.
        ///
        /// The collision shapes (design D5 table; matcher-unification): the `WireOwner` row
        /// (row 8; design D5; matcher-unification) converges here as `sw_fabric_owner_two_members`.
        /// The co-located shapes (rows 5, 7, 10, 12; design D5; matcher-unification) refuse at
        /// compile, before this matrix's `compile`, and are pinned by `intent::refuse::compile_tests`: `refuse_co_located_link_holders`,
        /// `refuse_co_located_hw_fabric_attach`, `refuse_co_located_wire_members`,
        /// `refuse_member_co_located_with_forwarder`, `refuse_co_located_downlink_consumers`.
        mod shapes {
            use super::*;

            fn intent(tenants: Vec<Tenant>) -> Intent {
                Intent {
                    tenants,
                    ..Intent::empty()
                }
            }

            /// Port origin, root kernel: the kernel terminates `p7`.
            pub(super) fn port_on_root_kernel() -> Intent {
                Intent {
                    ports: vec![port("p7", 7, KERNEL)],
                    ..intent(vec![])
                }
            }

            /// Port origin, root restricted-to-kernel: the drawer terminates `p7` in root.
            pub(super) fn port_on_root_restricted() -> Intent {
                Intent {
                    ports: vec![port("p7", 7, "sec")],
                    ..intent(vec![kernel_tenant(16), drawer("sec", KERNEL)])
                }
            }

            /// Port origin, own child: an isolated poll tenant terminates `p7`.
            pub(super) fn port_on_own_child() -> Intent {
                Intent {
                    ports: vec![port("p7", 7, "vpp")],
                    ..intent(vec![poll("vpp")])
                }
            }

            /// Port origin, holder's child: the holder and its drawer each terminate a port.
            pub(super) fn port_on_holder_child() -> Intent {
                Intent {
                    ports: vec![port("p7", 7, "pri"), port("p8", 8, "sec")],
                    ..intent(vec![holder("pri"), drawer("sec", "pri")])
                }
            }

            /// Link sides, root kernel to own child.
            pub(super) fn link_root_kernel_to_child() -> Intent {
                Intent {
                    links: vec![link("l0", KERNEL, "vpp")],
                    ..intent(vec![kernel_tenant(16), poll("vpp")])
                }
            }

            /// Link sides, own child to own child.
            pub(super) fn link_child_to_child() -> Intent {
                Intent {
                    links: vec![link("l0", "a", "b")],
                    ..intent(vec![poll("a"), poll("b")])
                }
            }

            /// Link sides, root restricted-to-kernel to own child.
            pub(super) fn link_root_restricted_to_child() -> Intent {
                Intent {
                    links: vec![link("l0", "sec", "vpp")],
                    ..intent(vec![kernel_tenant(16), drawer("sec", KERNEL), poll("vpp")])
                }
            }

            /// Link sides, holder's child to own child.
            pub(super) fn link_holder_child_to_child() -> Intent {
                Intent {
                    links: vec![link("l0", "sec", "vpp")],
                    ..intent(vec![holder("pri"), drawer("sec", "pri"), poll("vpp")])
                }
            }

            /// Attach origin, own child: the V-DPSW-5 hardware fabric over the kernel's `uplink`.
            pub(super) fn attach_own_child() -> Intent {
                let lan = fabric(
                    "lan",
                    Switching::Hardware,
                    KERNEL,
                    vec![p("uplink"), t("edge")],
                );
                Intent {
                    ports: vec![port("uplink", 7, KERNEL)],
                    fabrics: vec![lan],
                    ..intent(vec![poll("edge")])
                }
            }

            /// Attach origin, root kernel, no demux edge: the kernel is a member of its own
            /// hardware fabric (the bead dpaa2-controlplane-6pd class).
            pub(super) fn attach_root_kernel_no_demux() -> Intent {
                let lan = fabric(
                    "lan",
                    Switching::Hardware,
                    KERNEL,
                    vec![p("uplink"), t(KERNEL)],
                );
                Intent {
                    ports: vec![port("uplink", 7, KERNEL)],
                    fabrics: vec![lan],
                    ..intent(vec![])
                }
            }

            /// Attach origin, root restricted-to-kernel, no demux edge.
            pub(super) fn attach_root_restricted_no_demux() -> Intent {
                let lan = fabric(
                    "lan",
                    Switching::Hardware,
                    KERNEL,
                    vec![p("uplink"), t("sec")],
                );
                Intent {
                    ports: vec![port("uplink", 7, KERNEL)],
                    fabrics: vec![lan],
                    ..intent(vec![kernel_tenant(16), drawer("sec", KERNEL)])
                }
            }

            /// Attach origin, holder's child.
            pub(super) fn attach_holder_child() -> Intent {
                let lan = fabric(
                    "lan",
                    Switching::Hardware,
                    KERNEL,
                    vec![p("uplink"), t("sec")],
                );
                Intent {
                    ports: vec![port("uplink", 7, KERNEL)],
                    fabrics: vec![lan],
                    ..intent(vec![holder("pri"), drawer("sec", "pri")])
                }
            }

            /// Software fabric, wire owner in root kernel, one member in its own child.
            pub(super) fn sw_fabric_owner_root_kernel() -> Intent {
                Intent {
                    fabrics: vec![fabric("br", Switching::Software, KERNEL, vec![t("vpp")])],
                    ..intent(vec![kernel_tenant(16), poll("vpp")])
                }
            }

            /// Software fabric, wire owner in root kernel holding one same-label row per member
            /// (D5 row 8; design D2; matcher-unification): the peer rung pairs each row.
            pub(super) fn sw_fabric_owner_two_members() -> Intent {
                Intent {
                    fabrics: vec![fabric(
                        "br",
                        Switching::Software,
                        KERNEL,
                        vec![t("a"), t("b")],
                    )],
                    ..intent(vec![kernel_tenant(16), poll("a"), poll("b")])
                }
            }

            /// Software fabric, wire owner in root restricted-to-kernel.
            pub(super) fn sw_fabric_owner_root_restricted() -> Intent {
                Intent {
                    fabrics: vec![fabric("br", Switching::Software, "sec", vec![t("vpp")])],
                    ..intent(vec![kernel_tenant(16), drawer("sec", KERNEL), poll("vpp")])
                }
            }

            /// Software fabric, wire owner and member each in their own child.
            pub(super) fn sw_fabric_owner_own_child() -> Intent {
                Intent {
                    fabrics: vec![fabric("br", Switching::Software, "vpp", vec![t("a")])],
                    ..intent(vec![poll("vpp"), poll("a")])
                }
            }

            /// Software fabric, wire owner in its own child holding one same-label row per
            /// member (row 8; design D5; matcher-unification): the population pass pairs each.
            pub(super) fn sw_fabric_owner_own_child_two_members() -> Intent {
                Intent {
                    fabrics: vec![fabric(
                        "br",
                        Switching::Software,
                        "vpp",
                        vec![t("a"), t("b")],
                    )],
                    ..intent(vec![poll("vpp"), poll("a"), poll("b")])
                }
            }

            /// Software fabric, wire owner in its holder's child.
            pub(super) fn sw_fabric_owner_holder_child() -> Intent {
                Intent {
                    fabrics: vec![fabric("br", Switching::Software, "sec", vec![t("vpp")])],
                    ..intent(vec![holder("pri"), drawer("sec", "pri"), poll("vpp")])
                }
            }

            /// Software fabric, wire member in root restricted-to-kernel.
            pub(super) fn sw_fabric_member_root_restricted() -> Intent {
                Intent {
                    fabrics: vec![fabric("br", Switching::Software, "vpp", vec![t("sec")])],
                    ..intent(vec![kernel_tenant(16), drawer("sec", KERNEL), poll("vpp")])
                }
            }

            /// Software fabric, wire member in its holder's child.
            pub(super) fn sw_fabric_member_holder_child() -> Intent {
                Intent {
                    fabrics: vec![fabric("br", Switching::Software, KERNEL, vec![t("sec")])],
                    ..intent(vec![kernel_tenant(16), holder("pri"), drawer("sec", "pri")])
                }
            }

            /// Chain: a child-forwarded software fabric lists a hardware fabric, so its forwarder
            /// attaches through the chained interface.
            pub(super) fn chain_sw_lists_hw() -> Intent {
                let lan = fabric("lan", Switching::Hardware, KERNEL, vec![p("uplink")]);
                let br = fabric("br", Switching::Software, "vpp", vec![t("a"), f("lan")]);
                Intent {
                    ports: vec![port("uplink", 7, KERNEL)],
                    fabrics: vec![lan, br],
                    ..intent(vec![poll("vpp"), poll("a")])
                }
            }

            /// Chain: a hardware fabric lists a kernel-forwarded software fabric, so the kernel
            /// attaches in root through the member interface (Attach root, no demux edge).
            pub(super) fn chain_hw_lists_sw() -> Intent {
                let lan = fabric(
                    "lan",
                    Switching::Hardware,
                    KERNEL,
                    vec![p("uplink"), f("br")],
                );
                let br = fabric("br", Switching::Software, KERNEL, vec![t("vpp")]);
                Intent {
                    ports: vec![port("uplink", 7, KERNEL)],
                    fabrics: vec![lan, br],
                    ..intent(vec![poll("vpp")])
                }
            }

            /// Downlink origin, root kernel and own child: the R1 kernel-steered shared uplink.
            pub(super) fn shared_uplink_kernel_steered() -> Intent {
                Intent {
                    ports: vec![port("p7", 7, KERNEL)],
                    shared_uplinks: vec![shared("wan", KERNEL, "p7", [KERNEL, "remote"])],
                    ..intent(vec![poll("remote")])
                }
            }

            /// Downlink origin, root restricted-to-kernel.
            pub(super) fn shared_uplink_root_restricted_consumer() -> Intent {
                Intent {
                    ports: vec![port("p7", 7, KERNEL)],
                    shared_uplinks: vec![shared("wan", KERNEL, "p7", ["sec", "remote"])],
                    ..intent(vec![drawer("sec", KERNEL), poll("remote")])
                }
            }

            /// Downlink origin, holder's child.
            pub(super) fn shared_uplink_holder_child_consumer() -> Intent {
                Intent {
                    ports: vec![port("p7", 7, KERNEL)],
                    shared_uplinks: vec![shared("wan", KERNEL, "p7", ["sec", "remote"])],
                    ..intent(vec![holder("pri"), drawer("sec", "pri"), poll("remote")])
                }
            }

            /// Downlink origin, own children, under a DPDK-claimed demux in the steering child.
            pub(super) fn shared_uplink_child_steered() -> Intent {
                Intent {
                    ports: vec![port("p7", 7, "vpp")],
                    shared_uplinks: vec![shared("wan", "vpp", "p7", ["vpp", "remote"])],
                    ..intent(vec![poll("vpp"), poll("remote")])
                }
            }

            /// Crypto: a dpseci has no executor, so the run refuses before any verb.
            pub(super) fn crypto_refused() -> Intent {
                Intent {
                    crypto: vec![Crypto {
                        tenant: "scratch".into(),
                        flows: 4,
                    }],
                    ..intent(vec![poll("scratch")])
                }
            }
        }

        /// The board the pipeline would compile against, with the kernel completed the same way.
        fn compiled(mut intent: Intent) -> (Intent, Compiled) {
            crate::complete_kernel(&mut intent, 16);
            let c = compile(&intent, &ref_inventory(16)).expect("the shape compiles");
            (intent, c)
        }

        /// An unseeded fake staged with headroom only, the V-ROLLBACK-1 operator staging:
        /// draw + 1 free DPL-born rows per pool family, beside the inventory's DPC-born dpmacs
        /// (the dispatch table's `NoCreate` row, which no pass creates).
        fn with_headroom(c: &Compiled) -> FakeBackend {
            with_headroom_at(c, FakeBackend::DEFAULT_ROOT)
        }

        /// [`with_headroom`] on a board opened at `root`.
        fn with_headroom_at(c: &Compiled, root: DprcId) -> FakeBackend {
            let snapshot = FakeBackend::new().with_inventory(ref_inventory(16));
            let (admission, _drift, _switches) = plan_admission(
                &c.plan,
                &Run::new(&snapshot, &snapshot, FakeBackend::DEFAULT_ROOT),
            )
            .unwrap();
            let mut mc = FakeBackend::new()
                .with_root(root)
                .with_inventory(ref_inventory(16));
            for &id in ref_inventory(16).dpmacs.keys() {
                let last = u8::try_from(id.into_inner()).unwrap();
                mc = mc.with_dpmac(id, LinkType::Phy, MacAddr::new([0x02, 0, 0, 0, 0, last]));
            }
            let mut ordinal = 1000;
            for (&family, &draw) in &admission.draw.pool {
                for _ in 0..=draw {
                    let row = ObservedPoolObject {
                        object: ObjectRef::new(family, ordinal),
                        label: RawLabel::from(""),
                        plugged: true,
                        drawn: false,
                    };
                    mc = mc.with_pool_object(root, row);
                    ordinal += 1;
                }
            }
            mc
        }

        /// The board scope of a planned container: root, or the child dprc carrying its label.
        fn scope_of(mc: &FakeBackend, container: &Container) -> Option<DprcId> {
            let Container::Child(name) = container else {
                return None;
            };
            let found = mc
                .observe_containers()
                .unwrap()
                .into_iter()
                .find_map(|(id, cont)| (cont.label.as_str() == name.as_str()).then_some(id));
            Some(found.unwrap_or_else(|| panic!("no container for {name}")))
        }

        /// Every planned dpni stands on the board in its planned container, by label.
        fn assert_every_dpni_reified(c: &Compiled, mc: &FakeBackend) {
            for o in c
                .plan
                .objects
                .iter()
                .filter(|o| o.key().family == Family::Dpni)
            {
                let scope = scope_of(mc, o.container());
                let rows = mc.observe_pool(scope, Family::Dpni).unwrap();
                assert!(
                    rows.iter().any(|r| r.label.as_str() == o.label().as_str()),
                    "planned {:?} is not on the board: {rows:?}",
                    o.key()
                );
            }
        }

        /// Scripts the board-only read-backs the fake never synthesizes, exactly as the first run
        /// dispatched them: each VFIO-bound child, and each created demux's detail.
        pub(super) fn with_board_only_read_backs(c: &Compiled, mut mc: FakeBackend) -> FakeBackend {
            let audit = mc.audit();
            let ids: Vec<DprcId> = mc.observe_containers().unwrap().keys().copied().collect();
            for id in ids {
                if audit.contains(&format!("vfio_bind:{id}")) {
                    mc = mc.with_bound_dprc(id, RawDriver::from("vfio-fsl-mc"));
                }
            }
            if let Some(demux) = c
                .plan
                .objects
                .iter()
                .find(|o| o.key().family == Family::Dpdmux)
            {
                let created = mc
                    .observe_pool(scope_of(&mc, demux.container()), Family::Dpdmux)
                    .unwrap()
                    .into_iter()
                    .find(|r| r.label.as_str() == demux.label().as_str())
                    .expect("the demux is created")
                    .object;
                let read_back = detail_of(&demux_cfg(c), &peers(c, &mc));
                mc = mc.with_dpdmux_detail(created, read_back);
            }
            mc
        }

        /// The convergence row: refusal-free on run 1, every dpni reified, nothing on run 2.
        fn converges_twice(intent: Intent) {
            let (intent, c) = compiled(intent);
            reify_guard(&c.plan).expect("every construct has an executor");
            let mc = with_headroom(&c);
            all_ensure_passes(&intent, &c, &mc);
            assert_every_dpni_reified(&c, &mc);

            let mc = with_board_only_read_backs(&c, mc);
            let (before, created) = (mc.audit().len(), mc.created_cfgs().len());
            reify_guard(&c.plan).expect("every construct has an executor");
            all_ensure_passes(&intent, &c, &mc);
            assert_eq!(
                mc.audit().len(),
                before,
                "the re-run dispatches nothing: {:?}",
                mc.audit()
            );
            assert_eq!(mc.created_cfgs().len(), created, "no dpni is re-created");
        }

        /// On a board opened at dprc.5, a root demux with its ports, a root link end and a
        /// root-to-child link converge in dprc.5, and the re-run dispatches nothing
        /// (object-mutations task 3.9.3). The fake refuses any act sent to a container it does
        /// not hold, dprc.1 included.
        #[test]
        fn another_root_converges_in_it_and_reruns_clean() {
            let root = DprcId::new(5);
            let mut intent = shapes::shared_uplink_kernel_steered();
            intent.tenants.push(poll("vpp"));
            intent.links.push(link("l0", KERNEL, "vpp"));
            let (intent, c) = compiled(intent);
            let mc = with_headroom_at(&c, root);
            all_ensure_passes_on(&intent, &c, &mc, root);
            assert_every_dpni_reified(&c, &mc);

            let mc = with_board_only_read_backs(&c, mc);
            let before = mc.audit().len();
            all_ensure_passes_on(&intent, &c, &mc, root);
            assert_eq!(
                mc.audit()[before..],
                [] as [String; 0],
                "the re-run dispatches nothing"
            );

            let listed = mc.observe_objects(None).unwrap();
            let lists = |object: ObjectRef| listed.iter().any(|row| row.object == object);
            for family in [Family::Dpdmux, Family::Dpni] {
                assert!(
                    listed.iter().any(|row| row.object.family() == family),
                    "dprc.5 lists no {family}: {listed:?}"
                );
            }
            let children = mc.observe_containers().unwrap();
            assert_eq!(children.len(), 2, "{children:?}");
            for id in children.keys() {
                assert!(*id > root, "{id} is numbered past the root");
                assert!(
                    lists(ObjectRef::new(Family::Dprc, id.into_inner())),
                    "dprc.5 is the parent of {id}"
                );
            }
        }

        /// The refusal row: the same typed refusal on both runs, before any verb.
        fn refuses_twice(intent: Intent) -> ReifyRefusal {
            let (_intent, c) = compiled(intent);
            let mc = with_headroom(&c);
            let first = reify_guard(&c.plan).expect_err("the shape refuses typed");
            let second = reify_guard(&c.plan).expect_err("the shape refuses typed");
            assert_eq!(first, second, "the refusal is identical across runs");
            assert!(mc.audit().is_empty(), "no verb reached the board");
            first
        }

        /// The perturbed convergence row (design D6 point 4; matcher-unification): run 1,
        /// then `perturb` makes a board where the identity assumption does not hold, then run
        /// 2 must converge and dispatch nothing.
        fn converges_after(intent: Intent, perturb: fn(&Compiled, FakeBackend) -> FakeBackend) {
            let (intent, c) = compiled(intent);
            let mc = with_headroom(&c);
            all_ensure_passes(&intent, &c, &mc);
            let mc = perturb(&c, with_board_only_read_backs(&c, mc));
            let before = mc.audit().len();
            all_ensure_passes(&intent, &c, &mc);
            assert_eq!(
                mc.audit()[before..],
                [] as [String; 0],
                "the perturbed re-run dispatches nothing"
            );
        }

        /// The first refusal the apply passes return, in pipeline order.
        fn first_refusal(intent: &Intent, c: &Compiled, mc: &FakeBackend) -> String {
            let cfg = ConvergeConfig {
                allow: Class::Disruptive,
                prune: true,
                ..ConvergeConfig::default()
            };
            let desired = c.desired_topology_root(intent);
            let passes: [&dyn Fn() -> Result<(), ActError>; 8] = [
                &|| {
                    plan_admission(&c.plan, &Run::new(mc, mc, FakeBackend::DEFAULT_ROOT))
                        .map(drop)
                        .map_err(ActError::from)
                },
                &|| {
                    converge_pools(
                        &c.plan,
                        &Run::new(mc, mc, FakeBackend::DEFAULT_ROOT),
                        cfg,
                        PoolPass::Grow,
                    )
                    .map(drop)
                },
                &|| ensure(&desired, &Run::new(mc, mc, FakeBackend::DEFAULT_ROOT), cfg).map(drop),
                &|| {
                    converge_containers(&c.plan, &Run::new(mc, mc, FakeBackend::DEFAULT_ROOT), cfg)
                        .map(drop)
                },
                &|| {
                    converge_population(&c.plan, &Run::new(mc, mc, FakeBackend::DEFAULT_ROOT), cfg)
                        .map(drop)
                },
                &|| {
                    converge_links(&c.plan, &Run::new(mc, mc, FakeBackend::DEFAULT_ROOT), cfg)
                        .map(drop)
                },
                &|| {
                    converge_switches(&c.plan, &Run::new(mc, mc, FakeBackend::DEFAULT_ROOT), cfg)
                        .map(drop)
                },
                &|| {
                    converge_demuxes(&c.plan, &Run::new(mc, mc, FakeBackend::DEFAULT_ROOT), cfg)
                        .map(drop)
                },
            ];
            for pass in passes {
                match pass() {
                    Ok(()) => {}
                    Err(ActError {
                        cause: Error::Config(text),
                        ..
                    }) => return text,
                    Err(other) => panic!("a refusal at match is a config refusal: {other:?}"),
                }
            }
            panic!("no pass refused the perturbed board")
        }

        /// The perturbed refusal row (design D4; matcher-unification): run 1, then `perturb`
        /// leaves an environment-made duplicate, then both re-runs return the same named
        /// refusal and nothing is dispatched after the perturbation.
        fn refuses_after(
            intent: Intent,
            perturb: fn(&Compiled, FakeBackend) -> FakeBackend,
        ) -> String {
            let (intent, c) = compiled(intent);
            let mc = with_headroom(&c);
            all_ensure_passes(&intent, &c, &mc);
            let mc = perturb(&c, with_board_only_read_backs(&c, mc));
            let before = mc.audit().len();
            let first = first_refusal(&intent, &c, &mc);
            assert_eq!(
                first,
                first_refusal(&intent, &c, &mc),
                "one refusal across runs"
            );
            assert_eq!(
                mc.audit()[before..],
                [] as [String; 0],
                "nothing dispatched after the perturbation"
            );
            first
        }

        /// Swaps which forwarder `br` row each member's row is wired to, so the wires disagree
        /// with handle order and only the peer rung pairs them.
        fn swap_br_wires(_c: &Compiled, mc: FakeBackend) -> FakeBackend {
            let scopes =
                std::iter::once(None).chain(mc.observe_containers().unwrap().into_keys().map(Some));
            let rows: Vec<DpniId> = scopes
                .map(|scope| {
                    mc.observe_pool(scope, Family::Dpni)
                        .unwrap()
                        .into_iter()
                        .filter(|r| r.label.as_str() == "br")
                        .map(|r| DpniId::new(r.object.ordinal()))
                        .collect::<Vec<_>>()
                })
                .find(|rows| rows.len() == 2)
                .expect("one container holds the forwarder's two br rows");
            let [low, high] = rows[..] else {
                unreachable!("two rows found");
            };
            let peer = |d| mc.dprc_get_connection(d).unwrap().expect("a wired br row");
            let (low_peer, high_peer) = (peer(low), peer(high));
            for d in [low, high] {
                mc.dprc_disconnect(FakeBackend::DEFAULT_ROOT, d).unwrap();
            }
            mc.dprc_connect(FakeBackend::DEFAULT_ROOT, low, high_peer)
                .unwrap();
            mc.dprc_connect(FakeBackend::DEFAULT_ROOT, high, low_peer)
                .unwrap();
            mc
        }

        fn duplicate_vpp_container(_c: &Compiled, mc: FakeBackend) -> FakeBackend {
            mc.dprc_create(
                FakeBackend::DEFAULT_ROOT,
                Options::DEFAULT,
                &ConstructName::from("vpp"),
            )
            .unwrap();
            mc
        }

        fn duplicate_root_dpsw(c: &Compiled, mc: FakeBackend) -> FakeBackend {
            let dpsw = planned_root_dpsws(&c.plan)[0];
            let cfg = cfg_from_attributes(dpsw.attributes()).unwrap();
            mc.create_dpsw_in(None, &cfg, dpsw.label()).unwrap();
            mc
        }

        fn duplicate_demux(c: &Compiled, mc: FakeBackend) -> FakeBackend {
            let demux = c
                .plan
                .objects
                .iter()
                .find(|o| o.key().family == Family::Dpdmux)
                .expect("a planned demux");
            let scope = scope_of(&mc, demux.container()).unwrap_or(FakeBackend::DEFAULT_ROOT);
            let row = ObservedPoolObject {
                object: ObjectRef::new(Family::Dpdmux, 9_999),
                label: RawLabel::from(demux.label().as_str()),
                plugged: true,
                drawn: false,
            };
            mc.with_pool_object(scope, row)
        }

        macro_rules! converges {
            ($($shape:ident),* $(,)?) => {
                $(
                    #[test]
                    fn $shape() {
                        converges_twice(shapes::$shape());
                    }
                )*
            };
        }

        converges! {
            port_on_root_kernel,
            port_on_root_restricted,
            port_on_own_child,
            port_on_holder_child,
            link_root_kernel_to_child,
            link_child_to_child,
            link_root_restricted_to_child,
            link_holder_child_to_child,
            attach_own_child,
            attach_root_kernel_no_demux,
            attach_root_restricted_no_demux,
            attach_holder_child,
            sw_fabric_owner_root_kernel,
            sw_fabric_owner_two_members,
            sw_fabric_owner_root_restricted,
            sw_fabric_owner_own_child,
            sw_fabric_owner_own_child_two_members,
            sw_fabric_owner_holder_child,
            sw_fabric_member_root_restricted,
            sw_fabric_member_holder_child,
            chain_sw_lists_hw,
            chain_hw_lists_sw,
            shared_uplink_kernel_steered,
            shared_uplink_root_restricted_consumer,
            shared_uplink_holder_child_consumer,
            shared_uplink_child_steered,
        }

        /// Each link end's row as the links pass resolves it, edge by edge.
        fn links_pass_pairing(c: &Compiled, mc: &FakeBackend) -> BTreeMap<ObjectKey, ObjectRef> {
            let children: BTreeMap<ConstructName, DprcId> = mc
                .observe_containers()
                .unwrap()
                .iter()
                .map(|(&id, cont)| (cont.label.clone(), id))
                .collect();
            let run = Run::new(mc, mc, FakeBackend::DEFAULT_ROOT);
            let cache = LinkPoolCache::new(&run);
            let mut pass = BTreeMap::new();
            for (a_key, b_key) in c
                .plan
                .edges
                .iter()
                .filter_map(dpaa2_api::intent::compiled::Edge::link_edge_dpnis)
            {
                let LinkEdgePlan::Wire { a, b } =
                    resolve_link_edge(&cache, &c.plan, a_key, b_key, &children).unwrap()
                else {
                    panic!("both ends resolve on this fixture");
                };
                for (key, slot) in [(a_key, a), (b_key, b)] {
                    if let LinkSlot::Have(end) = slot {
                        pass.insert(
                            key.clone(),
                            ObjectRef::new(Family::Dpni, end.dpni.into_inner()),
                        );
                    }
                }
            }
            pass
        }

        /// The root dpni rows as the relation reads them: label, wire, and the one config facet a
        /// pool row carries (no config read-back).
        fn root_board(mc: &FakeBackend) -> BTreeSet<dpaa2_api::plan::matcher::BoardObject> {
            use dpaa2_api::plan::matcher::{BoardObject, ConfigFacet, Handle};
            mc.observe_pool(None, Family::Dpni)
                .unwrap()
                .into_iter()
                .map(|r| BoardObject {
                    family: Family::Dpni,
                    handle: Handle::new(r.object.ordinal()),
                    label: Some(ConstructName::from(r.label.as_str())),
                    container: Container::Root,
                    anchor: BTreeSet::new(),
                    peer: mc
                        .dprc_get_connection(DpniId::new(r.object.ordinal()))
                        .unwrap()
                        .map(|o| ConstructName::from(o.to_string())),
                    config: ConfigFacet::Anchored,
                })
                .collect()
        }

        /// The links-pass conformance twin (design D6 item 3; matcher-unification): over a root
        /// holding two `br` rows where the higher handle is wired to member `a`, the pass's
        /// pairing of each root end equals `match_board`'s verdict restricted to (dpni, root),
        /// re-derived from the board rows and their wires (house rule 6). A first-label-match
        /// pairing differs on this fixture, so it would fail the twin. Pool rows carry no config
        /// read-back, so the family's rows are interchangeable (D5 row 8) and no refusal arm
        /// applies here.
        #[test]
        fn links_pass_pairing_is_the_relation_restricted() {
            use dpaa2_api::plan::matcher::{ConfigFacet, MatchObject, MatchVerdict, match_board};
            let c = compile(
                &super::switched::two_member_software_fabric_intent(),
                &ref_inventory(16),
            )
            .expect("the software-fabric intent compiles");
            let mc = FakeBackend::new();
            let (label, cfg) = (
                ConstructName::from("br"),
                dpaa2_api::families::dpni::DpniCfg::defaults(),
            );
            let member_row = |tenant: &str| {
                let child = mc
                    .dprc_create(
                        FakeBackend::DEFAULT_ROOT,
                        Options::DEFAULT,
                        &ConstructName::from(tenant),
                    )
                    .unwrap();
                let id = mc.create_dpni_in(child, &cfg, &label).unwrap();
                ObjectRef::new(Family::Dpni, id.into_inner())
            };
            let members = BTreeMap::from([
                (TenantName::from("a"), member_row("a")),
                (TenantName::from("b"), member_row("b")),
            ]);
            let low = mc.create_dpni(&label, &cfg).unwrap();
            let high = mc.create_dpni(&label, &cfg).unwrap();
            let high_ref = ObjectRef::new(Family::Dpni, high.into_inner());
            mc.dprc_connect(
                FakeBackend::DEFAULT_ROOT,
                high,
                members[&TenantName::from("a")],
            )
            .unwrap();
            mc.dprc_connect(
                FakeBackend::DEFAULT_ROOT,
                DpniId::new(members[&TenantName::from("a")].ordinal()),
                high_ref,
            )
            .unwrap();

            let pass = links_pass_pairing(&c, &mc);

            // The relation: match_board over the root dpni rows and the root link ends, each end
            // keyed to the member row its edge wires.
            let key_of = |o: ObjectRef| ConstructName::from(o.to_string());
            let board = root_board(&mc);
            let root_ends: Vec<(ObjectKey, TenantName)> = c
                .plan
                .edges
                .iter()
                .filter_map(dpaa2_api::intent::compiled::Edge::link_edge_dpnis)
                .map(|(a, b)| (a.clone(), b.tenant.clone()))
                .collect();
            let compiled: BTreeSet<MatchObject> = (0u32..)
                .zip(&root_ends)
                .map(|(row, (_, member))| MatchObject {
                    family: Family::Dpni,
                    name: label.clone(),
                    row,
                    container: Container::Root,
                    anchor: BTreeSet::new(),
                    peer: Some(key_of(members[member])),
                    config: ConfigFacet::Anchored,
                    from: None,
                })
                .collect();
            let MatchVerdict::Ok(verdict) = match_board(&board, &compiled) else {
                panic!("interchangeable rows never refuse");
            };
            let relation: BTreeMap<ObjectKey, ObjectRef> = verdict
                .pairs
                .iter()
                .map(|p| {
                    let (key, _) = &root_ends[usize::try_from(p.compiled.row).unwrap()];
                    (
                        key.clone(),
                        ObjectRef::new(Family::Dpni, p.handle.into_inner()),
                    )
                })
                .collect();
            assert!(verdict.created.is_empty() && verdict.removed.is_empty());

            let pass_root: BTreeMap<ObjectKey, ObjectRef> = root_ends
                .iter()
                .map(|(key, _)| (key.clone(), pass[key]))
                .collect();
            assert_eq!(
                pass_root, relation,
                "the pass pairs as the relation does, row for row"
            );
            let first_label: BTreeMap<ObjectKey, ObjectRef> = root_ends
                .iter()
                .map(|(key, _)| (key.clone(), ObjectRef::new(Family::Dpni, low.into_inner())))
                .collect();
            assert_ne!(
                first_label, relation,
                "a first-label-match pairing fails the twin"
            );
        }

        #[test]
        fn crypto_refused() {
            let refusal = refuses_twice(shapes::crypto_refused());
            assert_eq!(refusal.family, Family::Dpseci);
            assert_eq!(refusal.trigger, "crypto-provisioning change");
        }

        // D5 row 8 on a board whose wires disagree with handle order (design D6; matcher-unification).
        #[test]
        fn sw_fabric_owner_two_members_rewired() {
            converges_after(shapes::sw_fabric_owner_two_members(), swap_br_wires);
        }

        // D5 row 8 in the forwarder's own child, wires against handle order (design D6; matcher-unification).
        #[test]
        fn sw_fabric_owner_own_child_two_members_rewired() {
            converges_after(
                shapes::sw_fabric_owner_own_child_two_members(),
                swap_br_wires,
            );
        }

        // D5 row 14: a second container carrying the tenant label (design D4; matcher-unification).
        #[test]
        fn dprc_duplicate() {
            let text = refuses_after(shapes::port_on_own_child(), duplicate_vpp_container);
            assert!(text.contains("dprc `vpp`"), "{text}");
        }

        // D5 row 15: a second root dpsw carrying the fabric label (design D4; matcher-unification).
        #[test]
        fn dpsw_duplicate() {
            let text = refuses_after(shapes::attach_own_child(), duplicate_root_dpsw);
            assert!(text.contains("dpsw `lan`"), "{text}");
        }

        // D5 row 16: a second dpdmux carrying the shared uplink's label (design D4; matcher-unification).
        #[test]
        fn dpdmux_duplicate() {
            let text = refuses_after(shapes::shared_uplink_kernel_steered(), duplicate_demux);
            assert!(text.contains("dpdmux `wan`"), "{text}");
        }
    }
}
