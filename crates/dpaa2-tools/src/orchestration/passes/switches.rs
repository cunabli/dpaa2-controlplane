//! The switched-domain pass (dpsw-typestate task 6.4).

use std::collections::BTreeMap;

use super::links::LinkPoolCache;
use super::{
    ConvergeConfig, Pending, ambiguity_refusal, children_of, container_pending, link_container_id,
};
use crate::orchestration::run::Run;
use dpaa2_api::contract::{ActError, Acting, KernelControl, McControl};
use dpaa2_api::core::error::Error;
use dpaa2_api::core::family::Family;
use dpaa2_api::core::model::{DpmacId, DpniId, DprcId, ObjectRef};
use dpaa2_api::core::types::ConstructName;
use dpaa2_api::intent::compiled::{
    AttachPoint, Attributes, CompiledPlan, Container, ObjectKey, PlannedObject,
};
use dpaa2_api::plan::dpsw::{
    DriftRepair, InterposeStep, Interposition, SWITCH_CREATE_CLASS, SwitchPlan, SwitchStep,
    cfg_from_attributes, observed_face_of, plan_cfg_drift, plan_interposition,
    plan_switched_domain,
};
use dpaa2_api::plan::matcher::pair_singletons;
use dpaa2_api::plan::{Class, Transition};

/// The outcome of the switched-domain create pass (dpsw-typestate task 6.4), mirroring
/// [`LinkOutcome`](super::LinkOutcome): converged, or the whole pass refused because a create/recreate exceeds the
/// run's `--allow` gate (ADR-0015 decision 12). A teardown-verdict survivor is an
/// [`Error::Backend`], the [`prune_root_dpnis`](super::prune_root_dpnis) precedent.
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
pub(super) fn planned_root_dpsws(plan: &CompiledPlan) -> Vec<&PlannedObject> {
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
pub(super) fn switch_edges(plan: &CompiledPlan, dpsw: &ObjectKey) -> Vec<(u32, AttachPoint)> {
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

/// Resolves one planned switch-edge endpoint to the MC [`ObjectRef`] a `connect_switch_port`
/// peer renders (dpsw-typestate task 6.4): a bare dpmac is addressed directly; a member dpni is
/// resolved to the row the pass's one fabric pairing gave it (design D5; matcher-unification) —
/// the dpni the population/link passes already created by the time this runs. A dpni that cannot
/// be resolved yet is the typed [`Pending`] row (bead dpaa2-controlplane-eim), never a
/// silently-skipped edge.
pub(super) fn resolve_switch_peer<M: McControl>(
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
                run.connect_switch_port(dpsw, ifx, endpoint)?;
            }
            SwitchStep::PlugSwitch => {
                let dpsw =
                    created.expect("plan_switched_domain emits CreateSwitch before PlugSwitch");
                run.dprc_assign(run.root(), dpsw, None, Some(true))?;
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
