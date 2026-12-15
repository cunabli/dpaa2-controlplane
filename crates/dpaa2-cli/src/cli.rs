//! The root parser and the options every command shares (nested-cli task 1.4).

use std::path::PathBuf;

use clap::{ArgAction, Args, Parser, ValueEnum};

use crate::report::Format;
use crate::{flat, intent, mc, object, systemd};

// Declarative DPAA2 (DPNI↔DPMAC) provisioning for the LX2160A.
#[derive(Parser, Debug)]
#[command(name = "dpaa2ctl", version, about)]
pub(crate) struct Cli {
    #[command(flatten)]
    pub(crate) global: GlobalOptions,

    #[command(subcommand)]
    pub(crate) command: Command,
}

crate::commands::commands! {
    // The flat commands; this row goes at nested-cli task 5.9.
    #[command(flatten)]
    Flat => flat,
    #[command(about = "Act through the declared intent.")]
    Intent => intent,
    #[command(about = "Act on one Management Complex object directly.")]
    Object => object,
    #[command(about = "Read board-wide facts.")]
    Mc => mc,
    #[command(about = "Integrate with the host through systemd, built on the intent commands.")]
    Systemd => systemd,
}

/// The options every command accepts; the context unpacks them once.
#[derive(Args, Debug)]
pub struct GlobalOptions {
    /// Path to the desired-topology file.
    #[arg(
        long,
        default_value = "/etc/dpaa2/topology.toml",
        global = true,
        help = "Path to the desired-topology file"
    )]
    pub config: PathBuf,

    /// The fsl-mc root container to operate on.
    #[arg(
        long,
        default_value = dpaa2_mc::DEFAULT_CONTAINER,
        global = true,
        help = "The fsl-mc root container to operate on"
    )]
    pub container: String,

    /// The southbound strategy (mc-portal-backend design D6): `ledger` (default) routes each
    /// family by the migration ledger; `restool` forces every family to restool and never opens
    /// the portal.
    #[arg(
        long,
        value_enum,
        default_value_t = SouthboundArg::Ledger,
        global = true,
        help = "The southbound strategy: `ledger` (default) routes each family by the migration \
                ledger; `restool` forces every family to restool and never opens the portal"
    )]
    pub southbound: SouthboundArg,

    /// The form command output is written in (nested-cli task 2.1; nested-cli design D3).
    #[arg(
        long,
        value_enum,
        default_value_t = Format::Table,
        global = true,
        help = "The form command output is written in"
    )]
    pub format: Format,

    /// More diagnostics on stderr with each repeat (nested-cli task 2.1; nested-cli design D9).
    #[arg(
        short,
        long,
        action = ArgAction::Count,
        global = true,
        conflicts_with = "quiet",
        help = "Print more diagnostics on stderr: once for progress, twice for debugging \
                detail, three times for wire-level detail"
    )]
    pub verbose: u8,

    /// Errors only on stderr (nested-cli task 2.1; nested-cli design D9).
    #[arg(short, long, global = true, help = "Print only errors on stderr")]
    pub quiet: bool,
}

/// The `--southbound` strategy (mc-portal-backend design D6; provisioning-cli spec "Southbound
/// selection is an invocation concern"): chosen per invocation, never read from topology intent.
/// A CLI-side mirror so `dpaa2-api` stays free of the `clap` dependency.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, ValueEnum)]
pub enum SouthboundArg {
    /// Each family rides the backend the migration ledger defaults it to (the default).
    #[default]
    #[value(
        help = "Each family rides the backend the migration ledger defaults it to (the default)"
    )]
    Ledger,
    /// Every family rides restool and the portal is never opened (the incident lever).
    #[value(
        help = "Every family rides restool and the portal is never opened (the incident lever)"
    )]
    Restool,
}
