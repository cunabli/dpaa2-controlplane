//! The objects a plan derives, grouped by tenant in a table and listed singly in JSON, and the
//! ones no pass of the plan acts on (nested-cli task 3.2).

use std::collections::{BTreeMap, BTreeSet};

use dpaa2_api::core::family::Family;
use dpaa2_api::core::model::DprcId;
use dpaa2_api::core::types::ConstructName;
use dpaa2_api::intent::Intent;
use dpaa2_api::intent::compiled::{
    AttachPoint, Attributes, CompiledPlan, Container, Measurement, ObjectKey, PlannedObject,
    ProvenanceKey,
};
use dpaa2_api::plan::populate::ChildPlan;

use crate::report::cell::{ContainerName, Input, Inputs, Label, Maybe, TenantHeading};
use crate::report::{Value, table};

crate::report::report! {
    /// The objects of one tenant, family and label sized by the same inputs.
    record ObjectGroup {
        family: &'static str,
        label: Label,
        count: usize,
        inputs: Inputs,
        rate_mbps: Maybe<i64>,
    }
    /// The derived objects of one family no pass of the plan previews.
    record FamilyCount { family: &'static str, count: usize }
}

/// One derived object, with where it lives, its settings and what sized it.
#[derive(serde::Serialize, Debug)]
pub struct Object {
    /// The tenant it belongs to.
    pub tenant: String,
    /// The container it lives in.
    pub container: ContainerName,
    /// Its family.
    pub family: &'static str,
    /// Its label.
    pub label: Label,
    /// The settings it is created with.
    pub settings: Settings,
    /// The declared values that sized it.
    pub inputs: Inputs,
    /// The declared rate of the port it terminates, for a port's dpni.
    pub rate_mbps: Option<i64>,
    /// The count its derivation asked for, when a declared extra raised it.
    pub requested: Option<i64>,
    /// The declared extra added to the requested count.
    pub extra: Option<i64>,
}

/// The settings an object is created with, by family.
#[derive(serde::Serialize, Debug)]
#[serde(untagged)]
pub enum Settings {
    /// A dpni or a dpseci: its queues and its option names.
    Queues {
        /// The queue count.
        num_queues: usize,
        /// The option names.
        options: Vec<&'static str>,
    },
    /// A dpsw.
    Switch {
        /// The interface count.
        num_ifs: u32,
        /// The forwarding database count.
        max_fdbs: u32,
        /// The learnable addresses across the switch.
        max_fdb_entries: u32,
        /// Whether flooding is per forwarding database.
        per_fdb_flooding: bool,
        /// Whether broadcast is per forwarding database.
        per_fdb_broadcast: bool,
        /// Whether the control interface is on.
        ctrl_if: bool,
    },
    /// A dpdmux.
    Demux {
        /// The steering method.
        method: &'static str,
        /// The downlink count.
        num_ifs: u32,
        /// The default interface.
        default_if: u32,
        /// The address table size.
        max_dmat_entries: u16,
        /// The multicast group count.
        max_mc_groups: u16,
    },
    /// A family with no setting to choose, or a container created with the default options.
    Default {},
}

/// Every derived object: one entry each in JSON, grouped under its tenant in a table.
#[derive(serde::Serialize, Debug)]
#[serde(transparent)]
pub struct Objects(pub Vec<Object>);

impl Value for Objects {
    fn cell(&self) -> String {
        self.0.len().to_string()
    }

    fn show(&self, key: &str, depth: usize, color: bool, out: &mut String) {
        table::section(out, depth, key, self.0.len());
        let mut tenants: Vec<&str> = Vec::new();
        for object in &self.0 {
            if !tenants.contains(&object.tenant.as_str()) {
                tenants.push(&object.tenant);
            }
        }
        for tenant in tenants {
            let objects: Vec<&Object> = self.0.iter().filter(|o| o.tenant == tenant).collect();
            // A tenant's own container sits in its parent; the heading names where the rest live.
            let Some(home) = objects
                .iter()
                .find(|o| o.family != Family::Dprc.as_str())
                .or(objects.first())
            else {
                continue;
            };
            let heading = TenantHeading {
                tenant,
                container: &home.container,
            };
            heading.show(key, depth + 1, color, out);
            table::list(&groups(&objects), depth + 2, color, out);
        }
    }
}

/// One row per run of objects of one family and label sized by the same inputs, in the order
/// the objects come.
fn groups(objects: &[&Object]) -> Vec<ObjectGroup> {
    let mut rows: Vec<ObjectGroup> = Vec::new();
    for object in objects {
        match rows.last_mut() {
            Some(row)
                if row.family == object.family
                    && row.label == object.label
                    && row.inputs == object.inputs =>
            {
                row.count += 1;
            }
            _ => rows.push(ObjectGroup {
                family: object.family,
                label: object.label.clone(),
                count: 1,
                inputs: object.inputs.clone(),
                rate_mbps: Maybe(object.rate_mbps),
            }),
        }
    }
    rows
}

/// The derived objects no pass of the plan acts on or accounts for, by family; the count is of
/// objects.
#[derive(serde::Serialize, Debug)]
#[serde(transparent)]
pub struct NotPreviewed(pub Vec<FamilyCount>);

impl Value for NotPreviewed {
    fn cell(&self) -> String {
        self.total().to_string()
    }

    fn show(&self, key: &str, depth: usize, color: bool, out: &mut String) {
        table::section(out, depth, key, self.total());
        if !self.0.is_empty() {
            table::list(&self.0, depth + 1, color, out);
        }
    }
}

impl NotPreviewed {
    fn total(&self) -> usize {
        self.0.iter().map(|row| row.count).sum()
    }
}

/// Where a planned object lives: the root, or a tenant's child container, by its board id
/// when the board already holds it. `children` is the matcher's pairing of each tenant with
/// its observed container.
pub(super) fn container_name(
    container: &Container,
    root: &ContainerName,
    children: &BTreeMap<ConstructName, DprcId>,
) -> ContainerName {
    match container {
        Container::Root => root.clone(),
        Container::Child(tenant) => {
            let label = ConstructName::from(tenant.as_str());
            ContainerName {
                id: children.get(&label).map(ToString::to_string),
                label: Some(label),
            }
        }
    }
}

pub(super) fn planned_object(
    object: &PlannedObject,
    container: ContainerName,
    plan: &CompiledPlan,
    intent: &Intent,
) -> Object {
    let family = object.key().family;
    // A port's dpni is the one end of a port edge; the port is the one on that dpmac.
    let rate_mbps = plan
        .edges
        .iter()
        .filter_map(|edge| edge.port_edge_dpni())
        .find(|(key, _)| *key == object.key())
        .and_then(|(_, dpmac)| intent.ports.iter().find(|port| port.dpmac == dpmac))
        .map(|port| port.rate);
    let node = plan.provenance.get(object.provenance());
    let extra = node.and_then(|node| node.extra);
    Object {
        tenant: object.key().tenant.as_str().to_owned(),
        container,
        family: family.as_str(),
        label: Label(object.label().clone()),
        settings: settings(object.attributes()),
        inputs: inputs(plan, object, extra),
        rate_mbps,
        requested: extra.map(|_| node.map_or(0, |node| node.request)),
        extra,
    }
}

fn settings(attributes: &Attributes) -> Settings {
    match attributes {
        Attributes::Dpni { cfg } => Settings::Queues {
            num_queues: usize::from(cfg.num_queues.get()),
            options: cfg
                .options
                .flags()
                .iter()
                .map(|flag| flag.name())
                .chain(cfg.options.escapes().iter().map(|escape| escape.name()))
                .collect(),
        },
        Attributes::Dpseci { cfg } => Settings::Queues {
            num_queues: cfg.num_queues(),
            options: cfg.options().flags().iter().map(|flag| flag.name()).collect(),
        },
        Attributes::Dpsw {
            num_ifs,
            max_fdbs,
            max_fdb_entries,
            per_fdb_flooding,
            per_fdb_broadcast,
            ctrl_if,
        } => Settings::Switch {
            num_ifs: *num_ifs,
            max_fdbs: *max_fdbs,
            max_fdb_entries: *max_fdb_entries,
            per_fdb_flooding: *per_fdb_flooding,
            per_fdb_broadcast: *per_fdb_broadcast,
            ctrl_if: *ctrl_if,
        },
        Attributes::Dpdmux { cfg } => Settings::Demux {
            method: cfg.method.name(),
            num_ifs: cfg.num_ifs,
            default_if: cfg.default_if,
            max_dmat_entries: cfg.max_dmat_entries,
            max_mc_groups: cfg.max_mc_groups,
        },
        Attributes::Unsized | Attributes::Dprc { .. } => Settings::Default {},
    }
}

/// The values that sized `object`: the inputs of its own derivation, then the declared extra
/// when there is one. The thread count, which the library keys `T`, is written `threads`. A
/// demux shows only its interface count; its other values are its settings.
fn inputs(plan: &CompiledPlan, object: &PlannedObject, extra: Option<i64>) -> Inputs {
    let root = sizing_root(plan, object).unwrap_or_else(|| object.provenance().clone());
    let Some(node) = plan.provenance.get(&root) else {
        return Inputs(Vec::new());
    };
    let demux = matches!(object.attributes(), Attributes::Dpdmux { .. });
    Inputs(
        node.inputs
            .iter()
            .filter(|key| !demux || key.rule.as_str() == "dpdmux-num-ifs")
            .filter_map(|key| {
                let input = plan.provenance.get(key)?;
                let key = match key.rule.as_str() {
                    "T" => "threads",
                    rule => rule,
                };
                Some(Input {
                    key: key.to_owned(),
                    value: input.value,
                    measured: input.mark == Measurement::Measured,
                })
            })
            .chain(extra.map(|extra| Input {
                key: "extra".to_owned(),
                value: extra,
                measured: true,
            }))
            .collect(),
    )
}

/// A dpsw is sized by its address-table derivation, which takes the switch's own one as input.
fn sizing_root(plan: &CompiledPlan, object: &PlannedObject) -> Option<ProvenanceKey> {
    if !matches!(object.attributes(), Attributes::Dpsw { .. }) {
        return None;
    }
    let own = object.provenance();
    ["mac-table", "mac-table-default"]
        .into_iter()
        .map(|rule| ProvenanceKey::new(own.tenant.clone(), rule, own.construct.clone()))
        .find(|key| plan.provenance.contains_key(key))
}


/// The objects no pass of the plan acts on or accounts for: the root dpnis on an edge are the
/// reconcile's or the link pass's, the root pools the pool pass's, each tenant's container the
/// container pass's, switches and demuxes their own passes', and an existing child's residents
/// its population pass's. A child the run has yet to
/// create has no population pass in the plan, so its residents stay here.
pub(super) fn not_previewed(plan: &CompiledPlan, population: &[ChildPlan]) -> NotPreviewed {
    let populated: BTreeSet<&ConstructName> = population.iter().map(|child| &child.label).collect();
    // A root dpni on any edge is acted on by the reconcile or the link pass.
    let edged: BTreeSet<&ObjectKey> = plan
        .edges
        .iter()
        .flat_map(|edge| [edge.a(), edge.b()])
        .filter_map(|end| match end {
            AttachPoint::Object { key, .. } => Some(key),
            AttachPoint::Mac(_) => None,
        })
        .collect();
    let mut counts: BTreeMap<Family, usize> = BTreeMap::new();
    for object in &plan.objects {
        let family = object.key().family;
        let accounted = match object.container() {
            _ if matches!(family, Family::Dprc | Family::Dpsw | Family::Dpdmux) => true,
            Container::Root => {
                matches!(
                    family,
                    Family::Dpbp | Family::Dpmcp | Family::Dpcon | Family::Dpio
                ) || (family == Family::Dpni && edged.contains(object.key()))
            }
            Container::Child(tenant) => {
                populated.contains(&ConstructName::from(tenant.as_str()))
                    && matches!(
                        family,
                        Family::Dpni
                            | Family::Dpbp
                            | Family::Dpmcp
                            | Family::Dpcon
                            | Family::Dpio
                            | Family::Dpseci
                    )
            }
        };
        if !accounted {
            *counts.entry(family).or_insert(0) += 1;
        }
    }
    NotPreviewed(
        counts
            .into_iter()
            .map(|(family, count)| FamilyCount {
                family: family.as_str(),
                count,
            })
            .collect(),
    )
}
