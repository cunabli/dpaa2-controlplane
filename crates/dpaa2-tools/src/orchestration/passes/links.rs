//! The link pass: each declared dpni-to-dpni link, in every container arrangement
//! (cross-dprc-links task 5.2).

use std::cell::RefCell;
use std::collections::BTreeMap;

use super::population::plan_population;
use super::switches::switch_edges;
use super::{ConvergeConfig, children_of, link_container_id, link_observe_scope};
use crate::orchestration::population::observe_link_census;
use crate::orchestration::run::Run;
use dpaa2_api::contract::{ActError, Acting, KernelControl, McControl};
use dpaa2_api::core::error::Error;
use dpaa2_api::core::family::Family;
use dpaa2_api::core::model::{DpniId, DprcId, ObjectRef};
use dpaa2_api::core::types::ConstructName;
use dpaa2_api::families::pool_lifecycle::ObservedPoolObject;
use dpaa2_api::intent::compiled::{
    AttachPoint, Attributes, CompiledPlan, Container, ObjectKey, PlannedObject, ProvenanceKey,
};
use dpaa2_api::plan::Class;
use dpaa2_api::plan::connect::{
    ChildDeferredVisibility, LinkDryRunAction, LinkEdgePlan, LinkEndState, LinkSlot, WireEnd,
    WireHeldRefusal, WirePlan, WireTransition, link_edge_plan, plan_wire,
};
use dpaa2_api::plan::matcher::{pair_fabric_dpnis, pair_link_ends};

/// The root-resident dpnis every planned demux or dpsw faces: each dpni a dpdmux downlink or
/// dpsw member edge faces ([`switch_edges`], the edge set [`plan_demuxes`] and
/// [`resolve_switch_peer`] resolve) that the plan places in [`Container::Root`] — a kernel
/// consumer's downlink or a kernel fabric member's host port, which no port edge or link end
/// carries, so [`converge_links`] creates it before the demux and switch passes connect it
/// (dpdmux-typestate design D9; bead dpaa2-controlplane-6pd).
pub(super) fn root_fabric_dpnis(plan: &CompiledPlan) -> Vec<&PlannedObject> {
    fabric_dpnis(plan)
        .into_iter()
        .filter(|o| o.container() == &Container::Root)
        .collect()
}

/// Every dpni a planned demux or dpsw faces, in any container — the ends
/// [`LinkPoolCache::fabric_dpnis`] pairs.
pub(super) fn fabric_dpnis(plan: &CompiledPlan) -> Vec<&PlannedObject> {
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

/// The outcome of the root-reconcile link pass (cross-dprc-links task 5.2 Half B) — the
/// dpni↔dpni analog of [`PopulationOutcome`](super::PopulationOutcome). Distinct because a link refusal is either the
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

/// A per-pass dpni pool-row cache for the link pass (link-hardening task 5.1, S27): each
/// container's `observe_pool(scope, Dpni)` rows are read ONCE per pass, so the N link edges resolve
/// (and the root ends plug) against one read per container instead of one per edge — the same
/// per-apply rescan prune the [`McControl::observe_container`] doc records. A create invalidates
/// the mutated container's entry, so a later edge re-reads it; the cache lives in the shell, never
/// as interior mutability behind the trait (the per-MC-command seam #10 drops into, cross-dprc-links design D6).
pub(super) struct LinkPoolCache<'m, M: McControl> {
    mc: &'m M,
    pub(super) root: DprcId,
    rows: RefCell<BTreeMap<Option<DprcId>, Vec<ObservedPoolObject>>>,
    ends: RefCell<Option<BTreeMap<ObjectKey, ObjectRef>>>,
    fabric: RefCell<Option<BTreeMap<ObjectKey, ObjectRef>>>,
}

impl<'m, M: McControl> LinkPoolCache<'m, M> {
    pub(super) fn new<K>(run: &'m Run<M, K>) -> Self {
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
    pub(super) fn fabric_dpnis(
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
pub(super) fn resolve_link_edge<'a, M: McControl>(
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
        run.dprc_assign(root, object, None, Some(true))?;
    }
    Ok(())
}

/// Whether any root demux consumer or dpsw member reads back absent or unplugged — the pre-pass
/// twin of [`materialize_root_fabric_dpnis`], judged from the cached root rows.
pub(super) fn root_fabric_dpnis_pending<M: McControl>(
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
    // The transition's ancestor is the run's root, under which the run issues every connect.
    if let WirePlan::Connect(WireTransition::ConnectWire { a, b, .. }) = wp {
        let peer = ObjectRef::new(Family::Dpni, b.dpni.into_inner());
        run.dprc_connect(a.dpni, peer)?;
        plug_root_link_end(run, a, cache, a_fresh)?;
        plug_root_link_end(run, b, cache, b_fresh)?;
        return Ok(Some((a.dpni, peer)));
    }
    Ok(None)
}

/// Converges every declared dpni↔dpni link toward the compiled plan — the root-reconcile link
/// pass (cross-dprc-links task 5.2; reconciler reqs "representable in every container
/// arrangement" and "disconnect-before-reconnect"). Mirrors [`converge_population`](super::converge_population):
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
///   [`Error::Backend`] (the [`converge_population`](super::converge_population) read-back precedent).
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
/// Display-only; it gates no convergence verdict (the same read [`converge_population`](super::converge_population)'s consent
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
