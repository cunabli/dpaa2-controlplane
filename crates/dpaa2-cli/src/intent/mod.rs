//! The `intent` commands: acting through the declared intent
//! (nested-cli task 1.4; nested-cli design D17).

use std::path::PathBuf;

use clap::ValueEnum;
use dpaa2_api::contract::McControl;
use dpaa2_api::core::error::Error;
use dpaa2_api::intent::Intent;
use dpaa2_api::intent::refuse::Compiled;
use dpaa2_tools::{Gate, GateRefusal};

use crate::error::mapping::Codes;
use crate::error::report::{ErrorReport, Failure, Reason};

crate::commands::commands!(parent:
    #[command(about = "Check the intent file alone, without a board.")]
    Check => check,
    #[command(about = "Show what applying the intent would change; change nothing.")]
    Plan => plan,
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

/// The word an option value is given as.
fn word(value: &impl ValueEnum) -> String {
    value
        .to_possible_value()
        .map_or_default(|value| value.get_name().to_owned())
}
