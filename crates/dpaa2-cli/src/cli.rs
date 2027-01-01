//! The root parser and the options every command shares (nested-cli task 1.4).

use std::path::PathBuf;

use anstyle::{AnsiColor, Style};
use clap::builder::{Styles, TypedValueParser};
use clap::{ArgAction, Args, Parser, ValueEnum};
use dpaa2_api::core::family::Family;
use dpaa2_api::core::model::DprcId;

use crate::error::catalogue::{self, Entry};
use crate::help;
use crate::report::Format;
use crate::report::color::ColorChoice;
use crate::{intent, mc, object, systemd};

// Declarative DPAA2 (DPNI↔DPMAC) provisioning for the LX2160A.
#[derive(Parser, Debug)]
// A command is optional only for `--explain`, which `run` checks (nested-cli task 2.4).
#[command(
    name = "dpaa2ctl",
    version,
    styles = STYLES,
    arg_required_else_help = true,
    override_usage = "dpaa2ctl [OPTIONS] <COMMAND>\n       dpaa2ctl [OPTIONS] --explain <CODE>"
)]
pub(crate) struct Cli {
    #[command(flatten)]
    pub(crate) global: GlobalOptions,

    #[command(subcommand)]
    pub(crate) command: Option<Command>,
}

/// Help and usage-error styles: bold and the basic green, yellow and red only
/// (nested-cli task 2.2; nested-cli design D10).
const STYLES: Styles = Styles::plain()
    .header(Style::new().bold())
    .usage(Style::new().bold())
    .literal(Style::new().bold())
    .error(AnsiColor::Red.on_default().bold())
    .valid(AnsiColor::Green.on_default())
    .invalid(AnsiColor::Yellow.on_default());

crate::commands::commands! {
    Intent => intent,
    Object => object,
    Mc => mc,
    Systemd => systemd,
}

// The options every command accepts; the context unpacks them once. Their help lives in
// api/help/global.cue (ADR-0029).
#[derive(Args, Debug)]
pub(crate) struct GlobalOptions {
    #[arg(long, default_value = "/etc/dpaa2/topology.toml", global = true)]
    pub(crate) config: PathBuf,

    // Only a dprc.N name is a root, refused as `--container` is (object-mutations task 3.9.1).
    #[arg(
        long,
        default_value = dpaa2_mc::DEFAULT_CONTAINER,
        global = true,
        value_parser = object::identity::of(Family::Dprc).map(|root| DprcId::new(root.object.ordinal()))
    )]
    pub(crate) root: DprcId,

    // mc-portal-backend design D6; nested-cli task 4.1.
    #[arg(long, value_enum, default_value_t = BackendChoice::Auto, global = true)]
    pub(crate) backend: BackendChoice,

    #[arg(long, value_enum, default_value_t = Format::Table, global = true)]
    pub(crate) format: Format,

    #[arg(long, value_enum, default_value_t = ColorChoice::Auto, global = true)]
    pub(crate) color: ColorChoice,

    #[arg(short, long, action = ArgAction::Count, global = true, conflicts_with = "quiet")]
    pub(crate) verbose: u8,

    #[arg(short, long, global = true)]
    pub(crate) quiet: bool,

    // nested-cli task 2.4; nested-cli design D7.
    #[arg(
        long,
        value_name = "CODE",
        global = true,
        value_parser = |code: &str| catalogue::lookup(code).ok_or_else(|| {
            help::invalid(help::ROOT, Some("explain"), "unknown", &[("code", code.to_owned())])
        })
    )]
    pub(crate) explain: Option<&'static Entry>,

    // nested-cli task 2.5; nested-cli design D11.
    #[arg(long, value_name = "FILE", global = true)]
    pub(crate) trace: Option<PathBuf>,
}

/// The `--backend` choice (mc-portal-backend design D6; nested-cli task 4.1): chosen per
/// invocation, never read from the intent. A CLI-side mirror so `dpaa2-api` stays free of the
/// `clap` dependency. A variant's doc is for the code; its help is hidden from clap and lives
/// in api/help/global.cue (ADR-0029).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, ValueEnum)]
pub enum BackendChoice {
    /// Each family rides the backend the migration record states (the default).
    #[default]
    #[value(help = None)]
    Auto,
    /// Every family rides restool and the portal is never opened.
    #[value(help = None)]
    Restool,
}
