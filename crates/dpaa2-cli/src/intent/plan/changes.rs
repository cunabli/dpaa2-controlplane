//! The change rows of a plan: the root ports' transitions, the root pools' creates and
//! destroys, and each existing child's population (nested-cli task 3.2).

use std::collections::BTreeSet;

use dpaa2_api::core::family::Family;
use dpaa2_api::core::model::{DpmacId, DpniId, ObservedTopology};
use dpaa2_api::core::types::ConstructName;
use dpaa2_api::families::pool_lifecycle::PoolDeltas;
use dpaa2_api::intent::compiled::{AttachPoint, CompiledPlan, ObjectKey};
use dpaa2_api::intent::{Intent, KERNEL};
use dpaa2_api::plan::pool::PoolDrift;
use dpaa2_api::plan::populate::{ChildDpseci, ChildPlan};
use dpaa2_api::plan::{Class, Transition};

use super::Change;
use crate::report::cell::{Action, ContainerName, Disruption, Maybe, ObjectName, Source, SourceKind};

/// One change row acting on `count` identical objects.
fn row(
    class: Class,
    action: Action,
    object: ObjectName,
    count: i64,
    container: &ContainerName,
    from: Option<Source>,
) -> Change {
    Change {
        class: Disruption(class),
        action,
        object,
        count: usize::try_from(count).unwrap_or_default(),
        peer: Maybe(None),
        r#in: container.clone(),
        from: Maybe(from),
    }
}

/// The reconcile transitions, one row each. Every transition acts on a root port's dpni: a
/// dpni the board holds is named by its board id, one this run creates by its port.
pub(super) fn transitions(
    transitions: &[Transition],
    intent: &Intent,
    observed: &ObservedTopology,
    root: &ContainerName,
) -> Vec<Change> {
    let wired_to = |dpni: DpniId| {
        observed
            .dpnis
            .iter()
            .find(|observed| observed.id == dpni)
            .and_then(|observed| observed.connected_to)
    };
    let mut created: BTreeSet<DpmacId> = BTreeSet::new();
    let mut rows = Vec::new();
    for transition in transitions {
        let (action, dpmac, dpni, has_peer) = match transition {
            Transition::Create { port, .. } => (Action::Create, Some(*port), None, false),
            Transition::Connect { port } => (Action::Connect, Some(*port), None, true),
            Transition::Bind { port } => (Action::Bind, Some(*port), None, false),
            Transition::SetMac { port, .. } => (Action::Config, Some(*port), None, false),
            Transition::Disconnect { dpni } => {
                (Action::Disconnect, wired_to(*dpni), Some(*dpni), true)
            }
            Transition::Unbind { proof } => {
                let dpni = proof.dpni();
                (Action::Unbind, wired_to(dpni), Some(dpni), false)
            }
            Transition::Destroy { dpni } => (Action::Destroy, wired_to(*dpni), Some(*dpni), false),
            Transition::SetLabel { dpni, .. } => {
                (Action::Config, wired_to(*dpni), Some(*dpni), false)
            }
        };
        if action == Action::Create
            && let Some(dpmac) = dpmac
        {
            created.insert(dpmac);
        }
        let port = dpmac.and_then(|dpmac| intent.ports.iter().find(|port| port.dpmac == dpmac));
        // A port's standing dpni is the one wired to its dpmac, until this run recreates it.
        let standing = dpni.or_else(|| {
            dpmac
                .filter(|dpmac| !created.contains(dpmac))
                .and_then(|dpmac| observed.dpni_connected_to(dpmac))
                .map(|observed| observed.id)
        });
        let object = match (standing, port) {
            (Some(dpni), _) => ObjectName::existing(Family::Dpni, dpni),
            (None, Some(port)) => ObjectName::planned(Family::Dpni, port.name.clone()),
            (None, None) => ObjectName::existing(Family::Dpmac, dpmac.map_or_default(|d| d.to_string())),
        };
        let mut change = row(
            transition.class(),
            action,
            object,
            1,
            root,
            port.map(|port| Source {
                kind: SourceKind::Port,
                construct: port.name.clone(),
            }),
        );
        change.peer = Maybe(
            dpmac
                .filter(|_| has_peer)
                .map(|dpmac| ObjectName::existing(Family::Dpmac, dpmac)),
        );
        rows.push(change);
    }
    rows
}

/// The creates, destroys and prunes of one pool family's delta, each one row for all its
/// objects; any of them makes the pool pass disruptive (`PoolDrift::headline`).
fn pool_rows(
    family: Family,
    label: &ConstructName,
    deltas: PoolDeltas,
    container: &ContainerName,
    from: &Source,
) -> Vec<Change> {
    let named = |action, count| {
        let object = ObjectName::planned(family, label.clone());
        (action, object, count, Some(from.clone()))
    };
    // A pruned object is declared by no one, so it has no label and comes from no construct.
    let pruned = (
        Action::Destroy,
        ObjectName::Unnamed { family },
        deltas.prune,
        None,
    );
    [
        named(Action::Create, deltas.create),
        named(Action::Destroy, deltas.destroy),
        pruned,
    ]
    .into_iter()
    .filter(|(_, _, count, _)| *count > 0)
    .map(|(action, object, count, from)| row(Class::Disruptive, action, object, count, container, from))
    .collect()
}

/// The root pools' creates and destroys and the root dpio seats the run adds; every pooled
/// root object belongs to the kernel.
pub(super) fn root_pools(drift: &PoolDrift, root: &ContainerName) -> Vec<Change> {
    let kernel = ConstructName::from(KERNEL);
    let from = Source {
        kind: SourceKind::Tenant,
        construct: kernel.clone(),
    };
    let mut rows: Vec<Change> = drift
        .families
        .iter()
        .filter_map(|pool| pool.disposition.ok().map(|deltas| (pool.family, deltas)))
        .flat_map(|(family, deltas)| pool_rows(family.family(), &kernel, deltas, root, &from))
        .collect();
    let deficit = drift.dpio_required - drift.dpio_observed;
    if deficit > 0 {
        let object = ObjectName::planned(Family::Dpio, kernel);
        rows.push(row(Class::Disruptive, Action::Create, object, deficit, root, Some(from)));
    }
    rows
}

/// The declared construct an object's edges come from: the port, link, fabric or shared
/// uplink whose edge ends on it.
pub(super) fn source_of(plan: &CompiledPlan, key: &ObjectKey) -> Option<Source> {
    plan.edges.iter().find_map(|edge| {
        let ends_here = [edge.a(), edge.b()]
            .into_iter()
            .any(|end| matches!(end, AttachPoint::Object { key: end, .. } if end == key));
        if !ends_here {
            return None;
        }
        let kind = match edge.provenance().rule.as_str() {
            "port-edge" => SourceKind::Port,
            "link-edge" => SourceKind::Link,
            "fabric-edge" | "fabric-wire" => SourceKind::Fabric,
            "dpdmux-uplink" | "dpdmux-downlink" => SourceKind::SharedUplink,
            _ => return None,
        };
        Some(Source {
            kind,
            construct: edge.provenance().construct.clone(),
        })
    })
}

/// One existing child's population: its dpnis' creates and connects, its pools' creates and
/// destroys, and the dpio seats and dpseci objects it adds or removes. A create is disruptive and
/// a connect alone hitless, as the pass's own headline (`ChildPlan::headline`) judges them.
pub(super) fn population(plan: &CompiledPlan, child: &ChildPlan) -> Vec<Change> {
    let container = ContainerName {
        id: Some(child.child.to_string()),
        label: Some(child.label.clone()),
    };
    let tenant = Source {
        kind: SourceKind::Tenant,
        construct: child.label.clone(),
    };
    let mut rows = Vec::new();
    for dpni in &child.dpnis {
        let from = source_of(plan, &dpni.key);
        if dpni.needs_create() {
            let object = ObjectName::planned(Family::Dpni, dpni.label.clone());
            rows.push(row(Class::Disruptive, Action::Create, object, 1, &container, from.clone()));
        }
        if dpni.needs_connect() {
            let object = dpni.observed.map_or_else(
                || ObjectName::planned(Family::Dpni, dpni.label.clone()),
                |id| ObjectName::existing(Family::Dpni, id),
            );
            let mut change = row(Class::Hitless, Action::Connect, object, 1, &container, from);
            change.peer = Maybe(dpni.peer.map(|peer| ObjectName::existing(peer.family(), peer)));
            rows.push(change);
        }
    }
    for (family, (_, _, disposition)) in &child.families {
        if let Ok(deltas) = disposition {
            rows.extend(pool_rows(family.family(), &child.label, *deltas, &container, &tenant));
        }
    }
    if child.seat_deficit() > 0 {
        let object = ObjectName::planned(Family::Dpio, child.label.clone());
        let count = child.seat_deficit();
        rows.push(row(Class::Disruptive, Action::Create, object, count, &container, Some(tenant.clone())));
    }
    if let ChildDpseci::Census(census) = &child.dpseci {
        let creates: i64 = census.delta.creates.values().sum();
        let destroys: i64 = census.delta.destroys.values().sum();
        for (action, count) in [(Action::Create, creates), (Action::Destroy, destroys)] {
            if count > 0 {
                let object = ObjectName::planned(Family::Dpseci, child.label.clone());
                rows.push(row(Class::Disruptive, action, object, count, &container, Some(tenant.clone())));
            }
        }
    }
    rows
}
