//! The `intent` commands: acting through the declared intent
//! (nested-cli task 1.4; nested-cli design D17).

use std::path::PathBuf;

crate::commands::commands!(parent:
    #[command(about = "Check the intent file alone, without a board.")]
    Check => check,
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
