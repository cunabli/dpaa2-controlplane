//! `dpaa2ctl`: the DPAA2 provisioning CLI.

use std::process::ExitCode;

use dpaa2_cli::board::SystemBoard;

fn main() -> ExitCode {
    dpaa2_cli::run(
        std::env::args_os(),
        SystemBoard,
        &mut std::io::stdout(),
        std::io::stderr(),
    )
}
