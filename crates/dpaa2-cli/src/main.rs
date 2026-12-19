//! `dpaa2ctl`: the DPAA2 provisioning CLI.

use std::io::IsTerminal;
use std::process::ExitCode;

use dpaa2_cli::board::SystemBoard;
use dpaa2_cli::report::color::TerminalFacts;

fn main() -> ExitCode {
    // The only place the environment is read (nested-cli design D2).
    let variable = |key| std::env::var(key).ok();
    let terminal = TerminalFacts {
        stdout_is_terminal: std::io::stdout().is_terminal(),
        stderr_is_terminal: std::io::stderr().is_terminal(),
        no_color: variable("NO_COLOR"),
        clicolor_force: variable("CLICOLOR_FORCE"),
        term: variable("TERM"),
        colorterm: variable("COLORTERM"),
        rust_log: variable("RUST_LOG"),
        // Read whole, so a value that is not unicode is refused, not ignored (R23; ADR-0024).
        #[cfg(feature = "board-witness")]
        test_hold: std::env::var_os("DPAA2CTL_TEST_HOLD_BEFORE_CHILD_POPULATION")
            .map(|value| value.to_string_lossy().into_owned()),
    };
    dpaa2_cli::run(
        std::env::args_os(),
        &terminal,
        SystemBoard,
        &mut std::io::stdout(),
        std::io::stderr(),
    )
    .into()
}
