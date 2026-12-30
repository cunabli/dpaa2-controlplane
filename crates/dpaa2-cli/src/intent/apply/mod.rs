//! `dpaa2ctl intent apply`: converges the board to the intent and writes no host file
//! (nested-cli task 3.3; nested-cli design D13).
//!
//! The run is the passes' typed outcome; the report renders it and judges nothing. Each declared
//! port's kernel interface name is an observation: it never changes the exit.

mod passes;
mod refusals;

use std::path::Path;
use std::process::ExitCode;

use dpaa2_api::contract::{ActError, KernelControl, McControl};
use dpaa2_api::core::error::Error;
use dpaa2_api::core::family::Family;
use dpaa2_api::core::model::{ObjectRef, Presence};
use dpaa2_api::families::dpio::SeatDisposition;
use dpaa2_api::families::pool_lifecycle::PoolDisposition;
use dpaa2_api::plan::rollback_exec::FailureDisposition;
use dpaa2_tools::engine::{FamilyPruneOutcome, PruneOutcome, RootDpniPruneOutcome};
use dpaa2_tools::orchestration::pipeline::Stopped;
use dpaa2_trace::CaptureSource;

pub(crate) use self::passes::{AfterConverged, Converged};
use self::passes::{Catalogued, Run, Step};
use super::{
    Convergence, PortFace, UnknownCeiling, Warnings, compile_warning, refused, unknown_ceilings,
};
use crate::board::{BoardProvider, BoardVisitor, Route, routes, word};
use crate::cli::BackendChoice;
use crate::context::Context;
use crate::error::mapping::{Coded, UNCLASSIFIED, code_while_acting};
use crate::error::report::{ErrorReport, Failure, Reason};
use crate::report::{IfAny, JsonOnly};
use crate::report::cell::{
    CommandLine, ContainerName, ConvergedHeadline, Disposition, InterfaceName, Label, Maybe,
    ObjectName, PruneKind,
};
use crate::report::journal::{Act, Unwind, act, attempted};

#[derive(clap::Args, Debug)]
pub(crate) struct Arguments {
    #[command(flatten)]
    convergence: Convergence,
}

crate::report::report! {
    /// One declared port: its dpni and the name the kernel gives its interface now.
    record DeclaredPort {
        port: Label,
        object: Maybe<ObjectName>,
        interface: Maybe<InterfaceName>,
        rename_with: Maybe<CommandLine>,
    }
    /// One undeclared object a prune pass found, and what it did with it.
    record Pruned {
        object: ObjectName,
        kind: PruneKind,
        disposition: Disposition,
    }
    /// Capacity the run leaves above what the intent needs; only a reboot clears it.
    record Surplus {
        object: ObjectName,
        count: i64,
        r#in: ContainerName,
    }
    /// What a converged run did.
    show Applied("convergence", 1) {
        #[serde(skip)]
        headline: ConvergedHeadline,
        backend: String,
        allow: String,
        on_failure: String,
        deadline: JsonOnly<u64>,
        changes: Vec<Act>,
        ceilings: IfAny<UnknownCeiling>,
        ports: Vec<DeclaredPort>,
        prune: Vec<Pruned>,
        clean_on_reboot: Vec<Surplus>,
        routes: JsonOnly<Vec<Route>>,
        warnings: Warnings,
    }
}

/// Converges the seated board; a refusal before acting is exit 3, a failure while acting exit 4
/// with what was undone and what remains.
pub(crate) fn run<P: BoardProvider>(
    arguments: &Arguments,
    context: &mut Context<'_, P>,
) -> Result<Applied, Failure> {
    converge_with(&arguments.convergence, context, &mut ())
}

/// Converges the seated board under `options` and runs `after` on a converged run while the board
/// is still seated; `systemd service apply` runs its host step there (nested-cli design D13).
pub(crate) fn converge_with<P: BoardProvider>(
    options: &Convergence,
    context: &mut Context<'_, P>,
    after: &mut impl AfterConverged,
) -> Result<Applied, Failure> {
    let mut ran = None;
    let _ = context.seat(Applying {
        options,
        file: &context.config,
        #[cfg(feature = "board-witness")]
        hold: context.hold,
        after,
        ran: &mut ran,
    })?;
    let run = ran.expect("a seated board runs the passes")?;
    let root = context.root.as_str();
    match run {
        Run::Converged(converged) => Ok(applied(
            &converged,
            options,
            root,
            word(&context.backend),
            context.backend == BackendChoice::Restool,
        )),
        Run::Stopped { by, standing } if standing.is_empty() => Err(stopped(&by)),
        Run::Stopped { by, standing } => Err(stopped(&by).acted(Unwind::standing(&standing, root))),
        Run::Late { outcome, standing } => {
            Err(refusals::late(&outcome).acted(Unwind::standing(&standing, root)))
        }
        Run::Failed {
            step,
            error,
            disposition,
        } => Err(failed(step, &error, &disposition, root)),
    }
}

/// The passes, run once the board is seated; they leave their outcome in `ran`.
struct Applying<'a, A> {
    options: &'a Convergence,
    file: &'a Path,
    #[cfg(feature = "board-witness")]
    hold: Option<std::time::Duration>,
    after: &'a mut A,
    ran: &'a mut Option<Result<Run, Failure>>,
}

impl<A: AfterConverged> BoardVisitor for Applying<'_, A> {
    fn visit<M: McControl + CaptureSource, K: KernelControl>(
        self,
        mc: M,
        kernel: K,
    ) -> Result<ExitCode, Error> {
        *self.ran = Some(passes::converge(
            mc,
            kernel,
            self.file,
            self.options,
            #[cfg(feature = "board-witness")]
            self.hold,
            self.after,
        ));
        Ok(ExitCode::SUCCESS)
    }
}

/// The refusal of the outcome that stopped a run, as each pass words it; an outcome with no
/// reason to give reports as unclassified.
fn stopped(by: &Stopped) -> Failure {
    match by {
        Stopped::Gate(refusal) => {
            Some(refusals::admission(refusal).unwrap_or_else(|| refused(refusal)))
        }
        Stopped::Pools(outcome) => refusals::pools(outcome),
        Stopped::Ports(outcome) => refusals::ports(outcome),
        Stopped::Containers(outcome) => refusals::containers(outcome),
        Stopped::Population(outcome) => refusals::population(outcome),
        Stopped::Links(outcome) => refusals::links(outcome),
        Stopped::Switches(outcome) => refusals::switches(outcome),
        Stopped::Demuxes(outcome) => refusals::demuxes(outcome),
        Stopped::ContainerPrune(outcome) => refusals::pruned_containers(outcome),
        Stopped::FamilyPrune(outcome) => refusals::family(outcome),
        Stopped::RootDpniPrune(outcome) => refusals::root_dpnis(outcome),
    }
    .unwrap_or_else(|| {
        Failure::refused(Reason::new(UNCLASSIFIED, &UNCLASSIFIED.entry().summary).into())
    })
}

/// The failure while acting: an overcommit by its own code, any other failure by the policy
/// that ran; in the error's own words, after the step it happened in.
fn failed(step: Step, error: &ActError, disposition: &FailureDisposition, root: &str) -> Failure {
    let act = error.act.as_ref().map(|act| attempted(act, root));
    let error = &error.cause;
    let overcommit = code_while_acting(error);
    let code = if overcommit == error.code() {
        disposition.code()
    } else {
        overcommit
    };
    Failure::while_acting(ErrorReport::from(
        Reason::from(error)
            .during(code, step.key(), step.words())
            .attempting(act),
    ))
        .acted(Unwind::of(disposition, root))
}

fn applied(
    converged: &Converged,
    options: &Convergence,
    root: &str,
    backend: String,
    forced: bool,
) -> Applied {
    Applied {
        headline: ConvergedHeadline,
        backend,
        allow: word(&options.allow),
        on_failure: word(&options.execution.on_failure),
        deadline: JsonOnly(options.deadline),
        changes: converged
            .journal
            .iter()
            .map(|record| act(record, root))
            .collect(),
        ceilings: IfAny(unknown_ceilings(&converged.warnings)),
        ports: ports(converged),
        prune: pruned(converged),
        clean_on_reboot: surplus(converged, root),
        routes: JsonOnly(routes(forced)),
        warnings: Warnings(converged.warnings.iter().map(compile_warning).collect()),
    }
}

/// Each declared port as observed after the passes.
fn ports(converged: &Converged) -> Vec<DeclaredPort> {
    converged
        .desired
        .ports()
        .iter()
        .filter(|port| port.presence == Presence::Present)
        .map(|port| {
            let face = PortFace::of(&port.name, converged.observed.dpni_connected_to(port.dpmac));
            DeclaredPort {
                port: Label(port.name.clone()),
                object: face.object,
                interface: face.interface,
                rename_with: face.rename_with,
            }
        })
        .collect()
}

/// What the prune passes report: undeclared containers, then root dpdmux, dpsw and dpni
/// objects. A pass that pruned destroyed its candidates; one that only reported kept them. A
/// container outside the fence the tool never touches.
fn pruned(converged: &Converged) -> Vec<Pruned> {
    let mut rows = Vec::new();
    let (items, done) = match &converged.containers {
        PruneOutcome::ReportOnly { items } => (Some(items), Disposition::Kept),
        PruneOutcome::Pruned { items } => (Some(items), Disposition::Destroy),
        _ => (None, Disposition::Kept),
    };
    if let Some(items) = items {
        for (id, item) in items {
            let disposition = if item.plan.is_some() {
                done
            } else {
                Disposition::Untouched
            };
            rows.push(Pruned {
                object: ObjectName::existing(Family::Dprc, id),
                kind: PruneKind::from(item.classification.bucket),
                disposition,
            });
        }
    }
    let candidate = |object: ObjectName, disposition| Pruned {
        object,
        kind: PruneKind::Candidate,
        disposition,
    };
    let objects = |list: &[ObjectRef], disposition| {
        list.iter()
            .map(move |object| candidate(ObjectName::existing(object.family(), object), disposition))
            .collect::<Vec<_>>()
    };
    for family in &converged.families {
        match family {
            FamilyPruneOutcome::ReportOnly { candidates, .. } => {
                rows.extend(objects(candidates, Disposition::Kept));
            }
            FamilyPruneOutcome::Pruned { pruned, .. } => {
                rows.extend(objects(pruned, Disposition::Destroy));
            }
            _ => {}
        }
    }
    let (dpnis, disposition) = match &converged.root_dpnis {
        RootDpniPruneOutcome::ReportOnly { candidates } => (candidates.as_slice(), Disposition::Kept),
        RootDpniPruneOutcome::Pruned { pruned } => (pruned.as_slice(), Disposition::Destroy),
        _ => (&[][..], Disposition::Kept),
    };
    rows.extend(
        dpnis
            .iter()
            .map(|dpni| candidate(ObjectName::existing(Family::Dpni, dpni), disposition)),
    );
    rows
}

/// The capacity above the intent's need that only a reboot clears: each root pool family, the
/// root dpio seats, then each child's dpio seats. The data counts objects of a family; it
/// names none.
fn surplus(converged: &Converged, root: &str) -> Vec<Surplus> {
    let in_root = ContainerName {
        id: Some(root.to_owned()),
        label: None,
    };
    let row = |family: Family, count: i64, container: &ContainerName| Surplus {
        object: ObjectName::Unnamed { family },
        count,
        r#in: container.clone(),
    };
    let mut rows = Vec::new();
    for pool in &converged.pools.families {
        if let PoolDisposition::RebootRequired(residue) = pool.residue() {
            let count = residue.observed - residue.required;
            rows.push(row(residue.family.family(), count, &in_root));
        }
    }
    if let SeatDisposition::RebootRequired(residue) = converged.pools.dpio_disposition() {
        rows.push(row(Family::Dpio, residue.observed - residue.required, &in_root));
    }
    for child in &converged.population {
        if let SeatDisposition::RebootRequired(residue) = child.dpio_disposition() {
            let container = ContainerName {
                id: Some(child.child.to_string()),
                label: Some(child.label.clone()),
            };
            rows.push(row(Family::Dpio, residue.observed - residue.required, &container));
        }
    }
    rows
}
