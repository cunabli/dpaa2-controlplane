//! The `intent` commands: acting through the declared intent
//! (nested-cli task 1.4; nested-cli design D17).

use std::path::PathBuf;

use clap::ValueEnum;
use dpaa2_api::contract::McControl;
use dpaa2_api::core::error::Error;
use dpaa2_api::core::family::Family;
use dpaa2_api::core::model::ObservedDpni;
use dpaa2_api::core::types::ConstructName;
use dpaa2_api::intent::Intent;
use dpaa2_api::intent::refuse::Compiled;
use dpaa2_api::plan::Class;
use dpaa2_api::plan::rollback::FailurePolicy;
use dpaa2_mc::{Backend, LEDGER_PROJECTION};
use dpaa2_tools::engine::ConvergeConfig;
use dpaa2_tools::{Gate, GateRefusal};

use crate::error::mapping::Codes;
use crate::error::report::{ErrorReport, Failure, Reason};
use crate::report::cell::{CommandLine, InterfaceName, Maybe, ObjectName};

crate::commands::commands!(parent:
    #[command(about = "Check the intent file alone, without a board.")]
    Check => check,
    #[command(about = "Show what applying the intent would change; change nothing.")]
    Plan => plan,
    #[command(about = "Converge the board to the intent; write no host file.")]
    Apply => apply,
    #[command(about = "Say whether the board matches the intent; change nothing.")]
    Status => status,
);

/// The intent file every intent command reads; it is not a global option.
#[derive(clap::Args, Debug)]
pub(crate) struct IntentFile {
    #[arg(
        long,
        value_name = "FILE",
        default_value = "/etc/dpaa2/topology.toml",
        help = "Path to the intent file"
    )]
    intent: PathBuf,
}

impl IntentFile {
    /// Reads and validates the file; a file that cannot be read is the failure's object.
    fn load(&self) -> Result<Intent, Failure> {
        dpaa2_config::load(&self.intent).map_err(|error| match error {
            Error::Io(_) => {
                Failure::refused(Reason::from(&error).about(self.intent.display()).into())
            }
            other => other.into(),
        })
    }

    /// Reads the file and compiles it against the seated board's inventory; a refused
    /// compile is one coded reason per refusal (nested-cli task 3.2).
    fn load_on_board<M: McControl>(&self, mc: &M) -> Result<(Intent, Compiled), Failure> {
        match dpaa2_tools::compile_on_board(mc, self.load()?)? {
            Gate::Admitted(intent, compiled) => Ok((intent, compiled)),
            Gate::Refused(refusal) => Err(refused(&refusal)),
        }
    }
}

/// The failure of a refused gate: a compile refusal in its catalogue detail, any other stage
/// in the summaries of its codes.
fn refused(refusal: &GateRefusal) -> Failure {
    match refusal {
        GateRefusal::Compile(refusals) => Failure::from_refusals(refusals),
        other => ErrorReport::new(
            other
                .codes()
                .into_iter()
                .map(|code| Reason::new(code, &code.entry().summary)),
        )
        .map(Failure::refused),
    }
    .expect("a refused gate holds at least one reason")
}

/// The options of a command that plans or runs a convergence.
#[derive(clap::Args, Debug)]
pub(crate) struct Execution {
    #[arg(
        long,
        help = "Tear down declared-absent ports and, behind `--allow disruptive`, undeclared \
                containers, the tool's most destructive act"
    )]
    prune: bool,
    #[arg(
        long,
        value_enum,
        default_value_t = OnFailure::Rollback,
        help = "What a mid-run failure does: `rollback` (default) unwinds this run's recorded \
                actuations in reverse order; `abort` leaves the executed prefix standing for \
                the next run"
    )]
    on_failure: OnFailure,
}

/// What a run does when a step fails midway.
#[derive(Clone, Copy, Debug, Default, ValueEnum)]
pub(crate) enum OnFailure {
    #[default]
    #[value(help = "Unwind this run's recorded actuations in reverse order (the default)")]
    Rollback,
    #[value(help = "Stop the run and leave the executed prefix standing for the next run")]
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

/// The options of a command that converges the board; `systemd service apply` takes the same
/// (nested-cli design D13).
#[derive(clap::Args, Debug)]
pub(crate) struct Convergence {
    #[command(flatten)]
    execution: Execution,
    #[arg(
        long,
        value_enum,
        default_value_t = Allow::Hitless,
        help = "Maximum disruption class the run may act on; a plan whose worst class is above \
                it is refused, changing nothing. Disruptive is never implied"
    )]
    allow: Allow,
    #[arg(
        long,
        value_name = "SECONDS",
        default_value_t = ConvergeConfig::default().deadline.as_secs(),
        help = "Overall time budget for the ports to converge, in seconds"
    )]
    deadline: u64,
}

/// The highest disruption class a run may act on.
#[derive(Clone, Copy, Debug, Default, ValueEnum)]
pub(crate) enum Allow {
    #[default]
    #[value(help = "Only relabels and attribute asserts (the default)")]
    Hitless,
    #[value(help = "Also a change that renames a held interface")]
    Boundary,
    #[value(help = "Also creating, destroying, connecting and rewiring objects")]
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

/// The word an option value is given as.
fn word(value: &impl ValueEnum) -> String {
    value
        .to_possible_value()
        .map_or_default(|value| value.get_name().to_owned())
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
