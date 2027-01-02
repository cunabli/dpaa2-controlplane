//! The shared-uplink pass (dpdmux-typestate task 4.2).

use super::links::LinkPoolCache;
use super::switches::{resolve_switch_peer, switch_edges};
use super::{
    ConvergeConfig, Pending, ambiguity_refusal, children_of, container_pending, link_container_id,
    link_observe_scope, root_declared,
};
use crate::orchestration::run::Run;
use dpaa2_api::contract::{ActError, Acting, KernelControl, McControl};
use dpaa2_api::core::error::Error;
use dpaa2_api::core::family::Family;
use dpaa2_api::core::model::{DpniId, ObjectRef};
use dpaa2_api::core::types::ConstructName;
use dpaa2_api::families::dpdmux::DpdmuxCfg;
use dpaa2_api::families::pool_lifecycle::{PoolFamily, census_of, derived_requirement};
use dpaa2_api::intent::compiled::{Attributes, CompiledPlan, PlannedObject};
use dpaa2_api::plan::Class;
use dpaa2_api::plan::dpdmux::{
    DemuxFace, MuxPlan, MuxRefusal, MuxStep, UPLINK_IF, observed_face_of as demux_face_of,
    plan_shared_uplink,
};
use dpaa2_api::plan::matcher::pair_singletons;

/// The outcome of the shared-uplink pass (dpdmux-typestate task 4.2), the [`SwitchOutcome`](super::SwitchOutcome)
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
                run.connect_demux_port(mux, UPLINK_IF, dpmac)?;
            }
            MuxStep::ConnectDownlink { ifx, dpni } => {
                let mux = demux.expect("a connect follows CreateDemux or a present demux");
                run.connect_demux_port(mux, ifx, dpni)?;
            }
            MuxStep::DestroyEndpoint { object } => {
                // The downlink's only teardown is the endpoint's destroy (dpdmux-typestate design D3).
                let dpni = DpniId::new(object.ordinal());
                kernel.unbind(dpni)?;
                mc.destroy(dpni)?;
            }
            MuxStep::PlugDemux { container } => {
                let mux = demux.expect("the plug follows CreateDemux or a present demux");
                run.dprc_assign(container, mux, None, Some(true))?;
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
