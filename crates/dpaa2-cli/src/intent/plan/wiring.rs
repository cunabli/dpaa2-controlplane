//! The wiring passes of a plan: links, switches and shared uplinks. Each stated act is a change
//! row, each refusal a refused row, and each construct a pass leaves alone is carried in JSON
//! only (nested-cli task 3.2).

use std::collections::BTreeMap;

use dpaa2_api::core::family::Family;
use dpaa2_api::core::types::ConstructName;
use dpaa2_api::core::model::{DprcId, ObjectRef};
use dpaa2_api::families::pool_lifecycle::ShrinkBelowDraw;
use dpaa2_api::intent::KERNEL;
use dpaa2_api::intent::compiled::{CompiledPlan, PlannedObject};
use dpaa2_api::plan::Class;
use dpaa2_api::plan::connect::{LinkDryRunAction, WireHeldRefusal};
use dpaa2_api::plan::dpdmux::{MuxPlan, MuxRefusal, MuxStep};
use dpaa2_api::plan::pool::PoolDrift;
use dpaa2_api::plan::populate::ChildPlan;
use dpaa2_tools::orchestration::passes::{DemuxVerdict, DemuxWork, LinkDryRun, SwitchVerdict, SwitchWork};

// The plan's own helper modules, not other commands.
use super::changes::source_of;
use super::objects::container_name;
use crate::report::reconcile::Change;
use crate::error::mapping::{Code, Coded};
use crate::report::JsonOnly;
use crate::report::cell::{Action, ContainerName, Disruption, Maybe, ObjectName, Source, SourceKind};

crate::report::report! {
    /// One construct a pass refuses to act on, with the public code of the refusal.
    record Refused {
        object: ObjectName,
        code: String,
        reason: &'static str,
        refusal: JsonOnly<Refusal>,
    }
}

/// A refusal as its parts.
#[derive(serde::Serialize, Debug)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Refusal {
    /// A link end is wired to another peer than the plan's.
    HeldLinkEnd {
        /// The held end, as `dpni.N`.
        end: String,
        /// The peer it is wired to.
        observed_peer: String,
        /// The peer the plan wires it to, when the plan names one.
        planned_peer: Option<String>,
    },
    /// A shared uplink's demux would face a peer its interface cannot take.
    IllegalEdge {
        /// The interface.
        interface: u32,
        /// The peer.
        peer: String,
    },
    /// A demux uplink faces another dpmac than the plan's.
    UplinkHeld {
        /// The dpmac it faces.
        observed: String,
    },
    /// A demux setting that cannot change in place differs from the intent.
    ImmutableDrift {},
    /// A pool's requirement is below the objects already drawn from it.
    BelowDraw {
        /// The pool's family.
        family: &'static str,
        /// The requirement.
        requirement: i64,
        /// The objects drawn.
        drawn: i64,
    },
}

fn refused(object: ObjectName, code: Code, refusal: Refusal) -> Refused {
    Refused {
        object,
        code: code.to_string(),
        reason: code.entry().title.as_str(),
        refusal: JsonOnly(refusal),
    }
}

/// A construct a pass leaves as it is, or cannot judge this run.
#[derive(serde::Serialize, Debug)]
pub struct Unchanged {
    /// The construct's object.
    pub object: ObjectName,
    /// `converged`, `pending` or `unobservable`.
    pub state: &'static str,
    /// What a pending construct waits on.
    pub waits_on: Option<ObjectName>,
}

fn unchanged(object: ObjectName, state: &'static str) -> Unchanged {
    Unchanged {
        object,
        state,
        waits_on: None,
    }
}

/// What the wiring passes state, sorted into acts, refusals and the rest.
#[derive(Default)]
pub(super) struct Wiring {
    pub(super) changes: Vec<Change>,
    pub(super) refused: Vec<Refused>,
    pub(super) unchanged: Vec<Unchanged>,
}

fn planned(object: &PlannedObject) -> ObjectName {
    ObjectName::planned(object.key().family, object.label().clone())
        .of_tenant(object.key().tenant.clone())
}

fn change(
    class: Class,
    action: Action,
    object: ObjectName,
    peer: Option<ObjectName>,
    container: ContainerName,
    from: Option<Source>,
) -> Change {
    Change {
        class: Disruption(class),
        action,
        object,
        count: 1,
        peer: Maybe(peer),
        r#in: container,
        from: Maybe(from),
    }
}

/// The name of container `id`: `root`'s name when it is `board_root`, the root the board was
/// opened at.
fn board_container(id: DprcId, board_root: DprcId, root: &ContainerName) -> ContainerName {
    if id == board_root {
        root.clone()
    } else {
        ContainerName {
            id: Some(id.to_string()),
            label: None,
        }
    }
}

fn held(object: ObjectName, refusal: &WireHeldRefusal) -> Refused {
    refused(
        object,
        refusal.code(),
        Refusal::HeldLinkEnd {
            end: refusal.end.dpni.to_string(),
            observed_peer: refusal.observed_peer.to_string(),
            planned_peer: refusal.planned_peer.map(|peer| peer.to_string()),
        },
    )
}

/// Each link: a connect, or the root fabric dpni the link pass creates; a held end is refused.
pub(super) fn links(
    plan: &CompiledPlan,
    links: &[LinkDryRun],
    board_root: DprcId,
    root: &ContainerName,
    out: &mut Wiring,
) {
    let object_of = |key| {
        plan.objects
            .iter()
            .find(|object| object.key() == key)
            .map(planned)
    };
    for link in links {
        let (Some(a), Some(b)) = (object_of(&link.a), object_of(&link.b)) else {
            continue;
        };
        let from = Source {
            kind: SourceKind::Link,
            construct: link.provenance.construct.clone(),
        };
        let class = link.action.class();
        let container = board_container(link.ancestor, board_root, root);
        match &link.action {
            LinkDryRunAction::Connect => out.changes.push(change(
                class,
                Action::Connect,
                a,
                Some(b),
                container,
                Some(from),
            )),
            LinkDryRunAction::CreateRootFabricDpni => out.changes.push(change(
                class,
                Action::Create,
                a,
                None,
                container,
                source_of(plan, &link.a),
            )),
            LinkDryRunAction::Converged => out.unchanged.push(unchanged(a, "converged")),
            LinkDryRunAction::Pending => out.unchanged.push(unchanged(a, "pending")),
            LinkDryRunAction::Held(refusal) => out
                .refused
                .push(held(ObjectName::existing(Family::Dpni, refusal.end.dpni), refusal)),
        }
    }
}

/// Each switch: its create, or the destroy and create of a recreate, in the class the switch
/// pass gives it.
pub(super) fn switches(work: &[SwitchWork<'_>], root: &ContainerName, out: &mut Wiring) {
    for switch in work {
        let object = planned(switch.obj);
        let from = Source {
            kind: SourceKind::Fabric,
            construct: switch.obj.provenance().construct.clone(),
        };
        let row = |action, object| {
            change(switch.class, action, object, None, root.clone(), Some(from.clone()))
        };
        match &switch.verdict {
            SwitchVerdict::Create => out.changes.push(row(Action::Create, object)),
            SwitchVerdict::Recreate { destroy } => {
                out.changes
                    .push(row(Action::Destroy, ObjectName::existing(destroy.family(), destroy)));
                out.changes.push(row(Action::Create, object));
            }
            SwitchVerdict::Converged => out.unchanged.push(unchanged(object, "converged")),
        }
    }
}

fn existing(object: ObjectRef) -> ObjectName {
    ObjectName::existing(object.family(), object)
}

/// Each shared uplink: one row per step its pass plans, each in the step's class, in the
/// container the step names or else the demux's own; a refused demux is a refused row.
pub(super) fn demuxes(
    work: &[DemuxWork<'_>],
    board_root: DprcId,
    root: &ContainerName,
    children: &BTreeMap<ConstructName, DprcId>,
    out: &mut Wiring,
) {
    for demux in work {
        let home = container_name(demux.obj.container(), root, children);
        let label = demux.obj.label().clone();
        let at = |interface| ObjectName::Planned {
            family: Family::Dpdmux,
            label: label.clone(),
            interface: Some(interface),
            tenant: Some(demux.obj.key().tenant.clone()),
            qualified: false,
        };
        let from = Source {
            kind: SourceKind::SharedUplink,
            construct: label.clone(),
        };
        match &demux.verdict {
            DemuxVerdict::Judged {
                present,
                plan: MuxPlan::Steps(steps),
            } => {
                let itself = present.map_or_else(|| planned(demux.obj), existing);
                if steps.is_empty() {
                    out.unchanged.push(unchanged(itself.clone(), "converged"));
                }
                for step in steps {
                    let (action, object, peer, container) = match step {
                        MuxStep::CreateCompanion { container } => (
                            Action::Create,
                            ObjectName::planned(Family::Dpmcp, demux.obj.key().tenant.as_str().into()),
                            None,
                            Some(*container),
                        ),
                        MuxStep::CreateDemux { container, .. } => {
                            (Action::Create, planned(demux.obj), None, Some(*container))
                        }
                        MuxStep::ConnectUplink { dpmac } => {
                            (Action::Connect, at(0), Some(existing(*dpmac)), None)
                        }
                        MuxStep::ConnectDownlink { ifx, dpni } => {
                            (Action::Connect, at(*ifx), Some(existing(*dpni)), None)
                        }
                        MuxStep::DestroyEndpoint { object } => {
                            (Action::Destroy, existing(*object), None, None)
                        }
                        MuxStep::PlugDemux { container } => {
                            (Action::Plug, itself.clone(), None, Some(*container))
                        }
                    };
                    out.changes.push(change(
                        step.class(),
                        action,
                        object,
                        peer,
                        container.map_or_else(|| home.clone(), |id| board_container(id, board_root, root)),
                        Some(from.clone()),
                    ));
                }
            }
            DemuxVerdict::Judged {
                present,
                plan: MuxPlan::Refused(refusal),
            } => {
                let object = present.map_or_else(|| planned(demux.obj), existing);
                let parts = match refusal {
                    MuxRefusal::IllegalEdge(edge) => Refusal::IllegalEdge {
                        interface: edge.interface,
                        peer: edge.peer.to_string(),
                    },
                    MuxRefusal::UplinkHeld { observed } => Refusal::UplinkHeld {
                        observed: observed.to_string(),
                    },
                    MuxRefusal::Drift(_) => Refusal::ImmutableDrift {},
                };
                out.refused.push(refused(object, refusal.code(), parts));
            }
            DemuxVerdict::Unobservable => {
                out.unchanged.push(unchanged(planned(demux.obj), "unobservable"));
            }
            DemuxVerdict::Pending(pending) => out.unchanged.push(Unchanged {
                object: planned(demux.obj),
                state: "pending",
                waits_on: Some(ObjectName::planned(pending.family, pending.waits_on.clone())),
            }),
        }
    }
}

fn below_draw(owner: &str, refusal: ShrinkBelowDraw) -> Refused {
    let family = refusal.family.family();
    refused(
        ObjectName::planned(family, owner.into()),
        refusal.code(),
        Refusal::BelowDraw {
            family: family.as_str(),
            requirement: refusal.requirement,
            drawn: refusal.drawn,
        },
    )
}

/// Each pool, at the root or in an existing child, whose requirement is below what is drawn.
pub(super) fn pool_refusals(drift: &PoolDrift, population: &[ChildPlan], out: &mut Wiring) {
    for pool in &drift.families {
        if let Err(refusal) = pool.disposition {
            out.refused.push(below_draw(KERNEL, refusal));
        }
    }
    for child in population {
        for (_, _, disposition) in child.families.values() {
            if let Err(refusal) = disposition {
                out.refused.push(below_draw(child.label.as_str(), *refusal));
            }
        }
    }
}
