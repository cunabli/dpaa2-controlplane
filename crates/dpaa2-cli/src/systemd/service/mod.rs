//! The `systemd service` commands: the intent's convergence followed by the host step that names
//! each port's network interface (nested-cli task 4.2; nested-cli design D13).

use std::path::PathBuf;

use dpaa2_tools::link;

crate::commands::commands!(parent:
    Plan => plan,
    Apply => apply,
);

// Where the host step's `.link` files go; both commands take the same option.
#[derive(clap::Args, Debug)]
pub(crate) struct LinkDirectory {
    #[arg(long, default_value = link::RUNTIME_NETWORK_DIR)]
    link_dir: PathBuf,
}
