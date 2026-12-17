//! `dpaa2ctl intent plan`: what applying the intent would change, changing nothing
//! (nested-cli task 3.2).
//!
//! The plan is the one `intent apply` executes: the same compile, observation, reconcile and
//! read-only passes, with the same arguments. The report projects it; it adds no fact and cites
//! no rule.

mod budgets;
mod changes;
mod objects;
mod wiring;

use std::collections::BTreeSet;
use std::process::ExitCode;

use dpaa2_api::contract::{KernelControl, McControl};
use dpaa2_api::core::error::Error;
use dpaa2_api::intent::refuse::Warning;
use dpaa2_api::core::model::ObservedTopology;
use dpaa2_api::intent::Intent;
use dpaa2_api::plan::AssertMismatch;
use dpaa2_api::plan::matcher;
use dpaa2_api::plan::reconcile::{ReconcileOptions, reconcile_with};
use dpaa2_api::plan::populate::ChildPlan;
use dpaa2_mc::{Backend, LEDGER_PROJECTION};
use dpaa2_tools::engine;
use dpaa2_trace::CaptureSource;

use self::budgets::{Budgets, Census, ContainerChange, Undeclared, UnknownCeiling};
use self::objects::{NotPreviewed, Objects};
use self::wiring::{Refused, Unchanged, Wiring};
use super::{Execution, IntentFile, word};
use crate::board::{BoardProvider, BoardVisitor};
use crate::cli::SouthboundArg;
use crate::context::Context;
use crate::error::report::Failure;
use crate::report::{IfAny, JsonOnly};
use crate::report::cell::{qualify_on_clash, 
    Action, ContainerName, Disruption, Headline, Label, MacAddress, Maybe, ObjectName, Source,
};

#[derive(clap::Args, Debug)]
pub(crate) struct Arguments {
    #[command(flatten)]
    file: IntentFile,
    #[command(flatten)]
    execution: Execution,
}

crate::report::report! {
    /// One change the plan makes, to `count` identical objects.
    record Change {
        class: Disruption,
        action: Action,
        object: ObjectName,
        count: usize,
        peer: Maybe<ObjectName>,
        r#in: ContainerName,
        from: Maybe<Source>,
    }
    /// What applying the intent would change.
    show Plan("plan", 1) {
        headline: Headline,
        backend: String,
        on_failure: String,
        changes: Vec<Change>,
        refused: Vec<Refused>,
        admission: Budgets,
        ceilings: IfAny<UnknownCeiling>,
        containers: Vec<ContainerChange>,
        prune: Vec<Undeclared>,
        assertions: IfAny<Assertion>,
        objects: Objects,
        not_previewed: NotPreviewed,
        unchanged: JsonOnly<Vec<Unchanged>>,
        routes: JsonOnly<Vec<Route>>,
        census: JsonOnly<Vec<Census>>,
        warnings: JsonOnly<Vec<CompileWarning>>,
        drift: JsonOnly<Vec<Drift>>,
    }
    /// A value the intent asserts that the board does not hold; reported, never written.
    record Assertion {
        port: Label,
        field: String,
        asserted: Maybe<MacAddress>,
        observed: Maybe<MacAddress>,
        detail: JsonOnly<String>,
    }
}

/// The backend one family's commands take this run.
#[derive(serde::Serialize, Debug)]
pub struct Route {
    /// The family.
    pub family: &'static str,
    /// `restool` or `portal`.
    pub backend: &'static str,
}

/// Each family with the backend its commands take: the ledger's, or restool for every family
/// when the invocation forces it.
fn routes(forced: bool) -> Vec<Route> {
    LEDGER_PROJECTION
        .iter()
        .map(|&(family, backend)| Route {
            family: family.as_str(),
            backend: if forced || backend == Backend::Restool {
                "restool"
            } else {
                "portal"
            },
        })
        .collect()
}

/// A note the compile attached to an accepted intent.
#[derive(serde::Serialize, Debug)]
#[serde(tag = "warning", rename_all = "snake_case")]
pub enum CompileWarning {
    /// The board gives no ceiling for a family, so the amount needed was not checked.
    UnknownCeiling {
        /// The family.
        family: &'static str,
        /// The amount needed.
        needed: i64,
    },
    /// A tenant's ports mix rate classes, so its thread count stands on no measurement.
    UnmeasuredCombination {
        /// The tenant.
        tenant: String,
        /// The rates mixed, in Mb/s.
        rates: Vec<i64>,
    },
}

/// A create-time attribute of a dpni that differs from the intent; never changed.
#[derive(serde::Serialize, Debug)]
pub struct Drift {
    /// The dpni, as `dpni.N`.
    pub dpni: String,
    /// The attribute.
    pub attribute: String,
    /// What the intent wants and what the board holds.
    pub detail: String,
}


/// Plans on the seated board; a refused intent is the failure, and nothing is changed.
pub(crate) fn run<P: BoardProvider>(
    arguments: &Arguments,
    context: &mut Context<'_, P>,
) -> Result<Plan, Failure> {
    let mut planned = None;
    let _ = context.seat(Planning {
        arguments,
        root: &context.container,
        backend: word(&context.southbound),
        forced: context.southbound == SouthboundArg::Restool,
        planned: &mut planned,
    })?;
    planned.expect("a seated board runs the plan")
}

/// The plan, made once the board is seated; it leaves its result in `planned`.
struct Planning<'a> {
    arguments: &'a Arguments,
    root: &'a str,
    backend: String,
    forced: bool,
    planned: &'a mut Option<Result<Plan, Failure>>,
}

impl BoardVisitor for Planning<'_> {
    fn visit<M: McControl + CaptureSource, K: KernelControl>(
        self,
        mc: M,
        kernel: K,
    ) -> Result<ExitCode, Error> {
        let plan = plan(&mc, &kernel, self.arguments, self.root, self.backend, self.forced);
        *self.planned = Some(plan);
        Ok(ExitCode::SUCCESS)
    }
}

fn plan<M: McControl, K: KernelControl>(
    mc: &M,
    kernel: &K,
    arguments: &Arguments,
    root: &str,
    backend: String,
    forced: bool,
) -> Result<Plan, Failure> {
    let (intent, compiled) = arguments.file.load_on_board(mc)?;
    let desired = compiled.desired_topology_root(&intent);
    let observed = engine::observe(mc, kernel)?;
    let reconciled = reconcile_with(
        &desired,
        &observed,
        ReconcileOptions {
            prune: arguments.execution.prune,
        },
        &BTreeSet::new(),
    );
    let (admission, pool_drift, switch_work) = engine::plan_admission(&compiled.plan, mc)?;
    let convergences = engine::plan_containers(&compiled.plan, mc)?;
    let undeclared = engine::plan_prune_report(&compiled.plan, mc)?;
    let population = engine::plan_population(&compiled.plan, mc, kernel)?;
    let links = engine::plan_links(&compiled.plan, mc)?;
    let demuxes = engine::plan_demuxes(&compiled.plan, mc)?;
    // The plan's worst class is the worst each pass judges for itself.
    let worst = [reconciled.headline(), pool_drift.headline()]
        .into_iter()
        .chain(population.iter().map(ChildPlan::headline))
        .chain(convergences.iter().map(|container| container.plan.headline()))
        .chain(links.iter().map(|link| link.action.class()))
        .chain(switch_work.iter().map(|switch| switch.class))
        .chain(demuxes.iter().map(|demux| demux.class))
        .max()
        .unwrap_or_default();
    // The container pass above refuses a tenant label on two containers, so the pairing holds.
    let children =
        matcher::pair_tenant_containers(&compiled.plan, &mc.observe_containers()?).unwrap_or_default();
    let root = ContainerName {
        id: Some(root.to_owned()),
        label: None,
    };
    let mut changes = changes::transitions(&reconciled.transitions, &intent, &observed, &root);
    changes.extend(changes::root_pools(&pool_drift, &root));
    for child in &population {
        changes.extend(changes::population(&compiled.plan, child));
    }
    let mut wiring = Wiring::default();
    wiring::pool_refusals(&pool_drift, &population, &mut wiring);
    wiring::links(&compiled.plan, &links, &root, &mut wiring);
    wiring::switches(&switch_work, &root, &mut wiring);
    wiring::demuxes(&demuxes, &root, &children, &mut wiring);
    changes.extend(wiring.changes);
    for change in &mut changes {
        if let Some(peer) = &mut change.peer.0 {
            qualify_on_clash(&mut change.object, peer);
        }
    }
    let objects = compiled
        .plan
        .order
        .iter()
        .filter_map(|key| compiled.plan.objects.iter().find(|o| o.key() == key))
        .map(|object| {
            let container = objects::container_name(object.container(), &root, &children);
            objects::planned_object(object, container, &compiled.plan, &intent)
        })
        .collect();
    Ok(Plan {
        headline: Headline::of(changes.len(), worst),
        backend,
        on_failure: word(&arguments.execution.on_failure),
        changes,
        refused: wiring.refused,
        admission: budgets::budgets(&admission, &root),
        ceilings: IfAny(budgets::unknown_ceilings(&compiled.warnings)),
        containers: budgets::containers(&convergences, &children, &population),
        prune: budgets::undeclared(&undeclared, arguments.execution.prune),
        assertions: IfAny(assertions(&reconciled.assertions, &intent, &observed)),
        objects: Objects(objects),
        not_previewed: objects::not_previewed(&compiled.plan, &population),
        unchanged: JsonOnly(wiring.unchanged),
        routes: JsonOnly(routes(forced)),
        census: JsonOnly(budgets::census(&pool_drift, &population, &root)),
        warnings: JsonOnly(compiled.warnings.iter().map(compile_warning).collect()),
        drift: JsonOnly(
            reconciled
                .drift
                .iter()
                .map(|drift| Drift {
                    dpni: drift.dpni.to_string(),
                    attribute: drift.attribute.clone(),
                    detail: drift.detail.clone(),
                })
                .collect(),
        ),
    })
}

/// Each assert-mode mismatch, its values read from the intent and the observation the plan was
/// reconciled against. Only the MAC is asserted: the declared one against the one read back.
fn assertions(
    mismatches: &[AssertMismatch],
    intent: &Intent,
    observed: &ObservedTopology,
) -> Vec<Assertion> {
    mismatches
        .iter()
        .map(|assertion| {
            let port = intent.ports.iter().find(|port| port.dpmac == assertion.port);
            let mac = assertion.field == "mac";
            Assertion {
                port: Label(port.map_or_else(
                    || assertion.port.to_string().as_str().into(),
                    |port| port.name.clone(),
                )),
                field: assertion.field.clone(),
                asserted: Maybe(port.and_then(|port| port.mac).filter(|_| mac).map(MacAddress)),
                observed: Maybe(
                    observed
                        .dpni_connected_to(assertion.port)
                        .and_then(|dpni| dpni.mac)
                        .filter(|_| mac)
                        .map(MacAddress),
                ),
                detail: JsonOnly(assertion.detail.clone()),
            }
        })
        .collect()
}

fn compile_warning(warning: &Warning) -> CompileWarning {
    match warning {
        Warning::UnknownCeiling { family, needed } => CompileWarning::UnknownCeiling {
            family: family.as_str(),
            needed: *needed,
        },
        Warning::UnmeasuredCombination { tenant, rates } => {
            CompileWarning::UnmeasuredCombination {
                tenant: tenant.as_str().to_owned(),
                rates: rates.clone(),
            }
        }
    }
}
