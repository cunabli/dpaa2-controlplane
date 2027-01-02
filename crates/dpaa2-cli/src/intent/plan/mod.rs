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
use std::path::Path;
use std::process::ExitCode;

use dpaa2_api::contract::{KernelControl, McControl};
use dpaa2_api::core::error::Error;
use dpaa2_api::core::model::{DesiredTopology, ObservedTopology};
use dpaa2_api::intent::refuse::Warning;
use dpaa2_api::plan::matcher;
use dpaa2_api::plan::reconcile::{ReconcileOptions, reconcile_with};
use dpaa2_api::plan::populate::ChildPlan;
use dpaa2_tools::orchestration::passes;
use dpaa2_tools::orchestration::run::Run;
use dpaa2_trace::CaptureSource;

use self::budgets::{Budgets, Census, ContainerChange, Undeclared};
pub(crate) use self::budgets::{UnknownCeiling, unknown_ceilings};
use self::objects::{NotPreviewed, Objects};
use self::wiring::{Refused, Unchanged, Wiring};
use super::{Execution, load_on_board};
use crate::board::{BoardProvider, BoardVisitor, Route, routes, word};
use crate::cli::BackendChoice;
use crate::context::Context;
use crate::error::report::Failure;
use crate::report::cell::{ContainerName, Headline, qualify_on_clash};
use crate::report::reconcile::{Assertion, Change, Drift, assertions, drift, transitions};
use crate::report::{IfAny, JsonOnly, Value};

#[derive(clap::Args, Debug)]
pub(crate) struct Arguments {
    #[command(flatten)]
    execution: Execution,
}

crate::report::report! {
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
        census: Vec<Census>,
        warnings: Warnings,
        drift: IfAny<Drift>,
    }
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

crate::report::report! {
    /// A tenant whose ports mix rate classes, as the table lists it.
    record Unmeasured {
        warning: &'static str,
        tenant: String,
        rates: String,
    }
}

/// The compile notes: JSON lists them all; the table leaves out an unknown ceiling, which
/// `ceilings` shows already.
#[derive(serde::Serialize, Debug)]
#[serde(transparent)]
pub struct Warnings(pub Vec<CompileWarning>);

impl Warnings {
    fn rows(&self) -> Vec<Unmeasured> {
        self.0
            .iter()
            .filter_map(|warning| match warning {
                CompileWarning::UnknownCeiling { .. } => None,
                CompileWarning::UnmeasuredCombination { tenant, rates } => Some(Unmeasured {
                    warning: "unmeasured_combination",
                    tenant: tenant.clone(),
                    rates: rates.iter().map(i64::to_string).collect::<Vec<_>>().join(", "),
                }),
            })
            .collect()
    }
}

impl Value for Warnings {
    fn cell(&self) -> String {
        self.rows().len().to_string()
    }

    fn show(&self, key: &str, depth: usize, color: bool, out: &mut String) {
        IfAny(self.rows()).show(key, depth, color, out);
    }
}

/// Plans on the seated board; a refused intent is the failure, and nothing is changed.
pub(crate) fn run<P: BoardProvider>(
    arguments: &Arguments,
    context: &mut Context<'_, P>,
) -> Result<Plan, Failure> {
    planned(&arguments.execution, context).map(|(plan, ..)| plan)
}

/// The plan under `execution`, with the topology it was planned to and the board it was planned
/// on; `systemd service plan` lists its host step from the two (nested-cli design D13).
pub(crate) fn planned<P: BoardProvider>(
    execution: &Execution,
    context: &Context<'_, P>,
) -> Result<(Plan, DesiredTopology, ObservedTopology), Failure> {
    let mut planned = None;
    let _ = context.seat(Planning {
        execution,
        file: &context.config,
        root: &context.root,
        backend: word(&context.backend),
        forced: context.backend == BackendChoice::Restool,
        planned: &mut planned,
    })?;
    planned.expect("a seated board runs the plan")
}

/// The plan, made once the board is seated; it leaves its result in `planned`.
struct Planning<'a> {
    execution: &'a Execution,
    file: &'a Path,
    root: &'a str,
    backend: String,
    forced: bool,
    planned: &'a mut Option<Result<(Plan, DesiredTopology, ObservedTopology), Failure>>,
}

impl BoardVisitor for Planning<'_> {
    fn visit<M: McControl + CaptureSource, K: KernelControl>(
        self,
        run: Run<M, K>,
    ) -> Result<ExitCode, Error> {
        let plan = plan(&run, self.execution, self.file, self.root, self.backend, self.forced);
        *self.planned = Some(plan);
        Ok(ExitCode::SUCCESS)
    }
}

fn plan<M: McControl, K: KernelControl>(
    run: &Run<M, K>,
    execution: &Execution,
    file: &Path,
    root: &str,
    backend: String,
    forced: bool,
) -> Result<(Plan, DesiredTopology, ObservedTopology), Failure> {
    let (mc, kernel) = (run.mc(), run.kernel());
    let (intent, compiled) = load_on_board(file, mc)?;
    let desired = compiled.desired_topology_root(&intent);
    let observed = passes::observe(mc, kernel)?;
    let reconciled = reconcile_with(
        &desired,
        &observed,
        ReconcileOptions {
            prune: execution.prune,
        },
        &BTreeSet::new(),
    );
    let (admission, pool_drift, switch_work) = passes::plan_admission(&compiled.plan, run)?;
    let convergences = passes::plan_containers(&compiled.plan, mc)?;
    let undeclared = passes::plan_prune_report(&compiled.plan, mc)?;
    let population = passes::plan_population(&compiled.plan, mc, kernel)?;
    let links = passes::plan_links(&compiled.plan, run)?;
    let demuxes = passes::plan_demuxes(&compiled.plan, run)?;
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
    let mut changes = transitions(&reconciled.transitions, &intent, &observed, &root);
    changes.extend(changes::root_pools(&pool_drift, &root));
    for child in &population {
        changes.extend(changes::population(&compiled.plan, child));
    }
    let mut wiring = Wiring::default();
    wiring::pool_refusals(&pool_drift, &population, &mut wiring);
    wiring::links(&compiled.plan, &links, run.root(), &root, &mut wiring);
    wiring::switches(&switch_work, &root, &mut wiring);
    wiring::demuxes(&demuxes, run.root(), &root, &children, &mut wiring);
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
    let plan = Plan {
        headline: Headline { worst },
        backend,
        on_failure: word(&execution.on_failure),
        changes,
        refused: wiring.refused,
        admission: budgets::budgets(&admission, &root),
        ceilings: IfAny(budgets::unknown_ceilings(&compiled.warnings)),
        containers: budgets::containers(&convergences, &children, &population),
        prune: budgets::undeclared(&undeclared, execution.prune),
        assertions: IfAny(assertions(&reconciled.assertions, &intent, &observed)),
        objects: Objects(objects),
        not_previewed: objects::not_previewed(&compiled.plan, &population),
        unchanged: JsonOnly(wiring.unchanged),
        routes: JsonOnly(routes(forced)),
        census: budgets::census(&pool_drift, &population, &root),
        warnings: Warnings(compiled.warnings.iter().map(compile_warning).collect()),
        drift: IfAny(drift(&reconciled.drift)),
    };
    Ok((plan, desired, observed))
}

/// A compile warning as the JSON form lists it.
pub(crate) fn compile_warning(warning: &Warning) -> CompileWarning {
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
