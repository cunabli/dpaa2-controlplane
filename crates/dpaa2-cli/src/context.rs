//! What every command runs with, built once per invocation (nested-cli task 1.4).

use std::io::Write;
use std::path::PathBuf;
#[cfg(feature = "board-witness")]
use std::time::Duration;

use dpaa2_api::core::model::DprcId;

use crate::board::BoardProvider;
use crate::cli::{BackendChoice, GlobalOptions};
use crate::report::Format;
use crate::report::color::{self, TerminalFacts};

/// The invocation's settings, its board provider and its two output streams.
pub struct Context<'a, P> {
    /// Path to the desired-topology file.
    pub config: PathBuf,
    /// The root container to operate on, as the backends are opened at it.
    pub root_container: DprcId,
    /// The root container's `dprc.N` name, as reports print it.
    pub root: String,
    /// Which backend carries each family.
    pub backend: BackendChoice,
    /// The form command output is written in.
    pub format: Format,
    /// Whether command output is colored.
    pub color: bool,
    /// How many times `--verbose` was given.
    pub verbose: u8,
    /// Whether `--quiet` was given.
    pub quiet: bool,
    /// The file the exchanges with the board go to, when `--trace` was given.
    pub trace: Option<PathBuf>,
    /// How long a run holds before child population, in the board witness build only
    /// (R23; ADR-0024).
    #[cfg(feature = "board-witness")]
    pub hold: Option<Duration>,
    /// Seats the backends when a command needs the board.
    pub provider: P,
    /// Where command output goes.
    pub stdout: &'a mut dyn Write,
    /// Where diagnostics go.
    pub stderr: &'a mut dyn Write,
}

impl<'a, P: BoardProvider> Context<'a, P> {
    /// Unpacks the global options beside the provider and the streams, and decides color from
    /// the options and the `terminal` facts; does no I/O.
    pub(crate) fn new(
        options: GlobalOptions,
        terminal: &TerminalFacts,
        provider: P,
        stdout: &'a mut dyn Write,
        stderr: &'a mut dyn Write,
    ) -> Self {
        // No `..`: a new global option fails to compile here until the context carries it.
        let GlobalOptions {
            config,
            root,
            backend,
            format,
            color,
            verbose,
            quiet,
            trace,
            // `run` answers `--explain` before any command (nested-cli task 2.4).
            explain: _,
        } = options;
        Self {
            config,
            root_container: root,
            root: root.to_string(),
            backend,
            format,
            color: color::colored(color, format, terminal.stdout_is_terminal, terminal),
            verbose,
            quiet,
            trace,
            #[cfg(feature = "board-witness")]
            hold: None,
            provider,
            stdout,
            stderr,
        }
    }
}
