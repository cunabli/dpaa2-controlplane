//! `dpaa2ctl`: the DPAA2 provisioning CLI.

use std::io::IsTerminal;
use std::process::ExitCode;

use dpaa2_cli::board::SystemBoard;
use dpaa2_cli::report::color::TerminalFacts;

fn main() -> ExitCode {
    // The only place the color environment is read (nested-cli design D2).
    let variable = |key| std::env::var(key).ok();
    let terminal = TerminalFacts {
        stdout_is_terminal: std::io::stdout().is_terminal(),
        stderr_is_terminal: std::io::stderr().is_terminal(),
        no_color: variable("NO_COLOR"),
        clicolor_force: variable("CLICOLOR_FORCE"),
        term: variable("TERM"),
        colorterm: variable("COLORTERM"),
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
