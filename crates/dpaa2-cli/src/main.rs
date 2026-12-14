//! `dpaa2ctl`: the DPAA2 provisioning CLI.

use std::process::ExitCode;

use dpaa2_cli::board::SystemBoard;

fn main() -> ExitCode {
    init_logging();
    dpaa2_cli::run(
        std::env::args_os(),
        SystemBoard,
        &mut std::io::stdout(),
        &mut std::io::stderr(),
    )
}

fn init_logging() {
    use tracing_subscriber::{EnvFilter, fmt};
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));
    // Ignore the error if a global subscriber is already installed (e.g. in tests).
    let _ = fmt().with_env_filter(filter).try_init();
}
