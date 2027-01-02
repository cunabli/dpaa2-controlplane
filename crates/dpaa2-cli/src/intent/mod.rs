//! The `intent` commands: acting through the declared intent
//! (nested-cli task 1.4; nested-cli design D17).

use std::path::Path;

use clap::ValueEnum;
use dpaa2_api::contract::McControl;
use dpaa2_api::core::family::Family;
use dpaa2_api::core::model::ObservedDpni;
use dpaa2_api::core::types::ConstructName;
use dpaa2_api::intent::Intent;
use dpaa2_api::intent::refuse::Compiled;
use dpaa2_api::plan::Class;
use dpaa2_api::plan::rollback::FailurePolicy;
use dpaa2_tools::orchestration::passes::ConvergeConfig;
use dpaa2_tools::{Gate, GateRefusal};

use crate::configuration::load;
use crate::error::mapping::{Coded, Codes};
use crate::error::report::{ErrorReport, Failure, Reason};
use crate::report::cell::{CommandLine, InterfaceName, Maybe, ObjectName};

crate::commands::commands!(parent:
    Check => check,
    Plan => plan,
    Apply => apply,
    Status => status,
);

// What `systemd service` runs of these commands (nested-cli design D13).
pub(crate) use self::apply::{AfterConverged, Applied, Converged, converge_with};
pub(crate) use self::plan::{Plan, planned};
// What apply shows of the compile warnings, as the plan shows them.
pub(crate) use self::plan::{UnknownCeiling, Warnings, compile_warning, unknown_ceilings};

/// Reads the file and compiles it against the seated board's inventory; a refused
/// compile is one coded reason per refusal (nested-cli task 3.2).
fn load_on_board<M: McControl>(file: &Path, mc: &M) -> Result<(Intent, Compiled), Failure> {
    match dpaa2_tools::compile_on_board(mc, load(file)?)? {
        Gate::Admitted(intent, compiled) => Ok((intent, compiled)),
        Gate::Refused(refusal) => Err(refused(&refusal)),
    }
}

/// The failure of a refused gate: a compile or completeness refusal in its catalogue detail, an
/// admission refusal in the summaries of its codes.
fn refused(refusal: &GateRefusal) -> Failure {
    match refusal {
        GateRefusal::Compile(refusals) => Failure::from_refusals(refusals),
        GateRefusal::Incomplete(refusal) => {
            Some(Failure::refused(Reason::of(refusal.code(), refusal).into()))
        }
        other @ GateRefusal::Admission(_) => ErrorReport::new(
            other
                .codes()
                .into_iter()
                .map(|code| Reason::new(code, &code.entry().summary)),
        )
        .map(Failure::refused),
    }
    .expect("a refused gate holds at least one reason")
}

// The options of a command that plans or runs a convergence.
#[derive(clap::Args, Debug)]
pub(crate) struct Execution {
    #[arg(long)]
    prune: bool,
    #[arg(long, value_enum, default_value_t = OnFailure::Rollback)]
    on_failure: OnFailure,
}

/// What a run does when a step fails midway.
#[derive(Clone, Copy, Debug, Default, ValueEnum)]
pub(crate) enum OnFailure {
    #[default]
    Rollback,
    Abort,
}

impl From<OnFailure> for FailurePolicy {
    fn from(choice: OnFailure) -> Self {
        match choice {
            OnFailure::Rollback => Self::Rollback,
            OnFailure::Abort => Self::Abort,
        }
    }
}

// The options of a command that converges the board; `systemd service apply` takes the same
// (nested-cli design D13).
#[derive(clap::Args, Debug)]
pub(crate) struct Convergence {
    #[command(flatten)]
    execution: Execution,
    #[arg(long, value_enum, default_value_t = Allow::Hitless)]
    allow: Allow,
    #[arg(
        long,
        value_name = "SECONDS",
        value_parser = crate::help::seconds,
        default_value_t = ConvergeConfig::default().deadline.as_secs()
    )]
    deadline: u64,
}

/// The highest disruption class a run may act on.
#[derive(Clone, Copy, Debug, Default, ValueEnum)]
pub(crate) enum Allow {
    #[default]
    Hitless,
    Boundary,
    Disruptive,
}

impl From<Allow> for Class {
    fn from(choice: Allow) -> Self {
        match choice {
            Allow::Hitless => Self::Hitless,
            Allow::Boundary => Self::Boundary,
            Allow::Disruptive => Self::Disruptive,
        }
    }
}

/// A declared port's dpni and the name the kernel gives its interface now, with the command that
/// renames it where that name differs from the declared one. An observation: it judges nothing
/// (nested-cli design D13).
struct PortFace {
    object: Maybe<ObjectName>,
    interface: Maybe<InterfaceName>,
    rename_with: Maybe<CommandLine>,
}

impl PortFace {
    /// The face of the port declared as `name`, whose dpmac is wired to `dpni`.
    fn of(name: &ConstructName, dpni: Option<&ObservedDpni>) -> Self {
        let kernel_name = dpni.and_then(|dpni| dpni.netdev.clone());
        let differs = kernel_name
            .as_deref()
            .is_some_and(|kernel_name| kernel_name != name.as_str());
        Self {
            object: Maybe(dpni.map(|dpni| ObjectName::existing(Family::Dpni, dpni.id))),
            interface: Maybe(kernel_name.map(InterfaceName)),
            rename_with: Maybe(differs.then_some(CommandLine::RENAME)),
        }
    }
}
