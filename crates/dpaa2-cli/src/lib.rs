//! Command-line frontend for DPAA2 provisioning: the text the `dpaa2ctl` binary prints.

pub mod board;
pub mod cli;
mod commands;
pub mod context;
mod flat;
mod intent;
mod mc;
mod object;
pub mod render;
pub mod report;
mod systemd;

use std::ffi::OsString;
use std::io::Write;
use std::process::ExitCode;
use std::sync::{Arc, Mutex, PoisonError};

use clap::builder::StyledStr;
use clap::error::{ContextKind, ContextValue, ErrorKind};
use clap::{CommandFactory, Parser};
use tracing_subscriber::EnvFilter;
use tracing_subscriber::filter::LevelFilter;

use crate::board::BoardProvider;
use crate::cli::Cli;
use crate::context::Context;

/// Runs one `dpaa2ctl` invocation: parses `arguments`, then runs the command on the board
/// `provider` seats, if the command needs one (nested-cli task 1.4; nested-cli design D2).
/// Help, version and usage errors go to the two streams and never ask for a board.
/// Diagnostics go to `stderr` for this invocation only (nested-cli task 2.1; nested-cli design D9).
pub fn run<I, T, P>(
    arguments: I,
    provider: P,
    stdout: &mut dyn Write,
    mut stderr: impl Write + Send + 'static,
) -> ExitCode
where
    I: IntoIterator<Item = T>,
    T: Into<OsString> + Clone,
    P: BoardProvider,
{
    let cli = match Cli::try_parse_from(arguments) {
        Ok(cli) => cli,
        Err(error) => {
            let text = parent_help(&error).unwrap_or_else(|| error.render());
            // A closed stream is ignored, as clap's own exit does.
            let _ = if error.use_stderr() {
                write!(stderr, "{text}")
            } else {
                write!(stdout, "{text}")
            };
            return ExitCode::from(u8::try_from(error.exit_code()).unwrap_or(1));
        }
    };
    let Cli { global, command } = cli;
    let shared = SharedWriter(Arc::new(Mutex::new(Box::new(stderr))));
    let mut context_stderr = shared.clone();
    let mut context = Context::new(global, provider, stdout, &mut context_stderr);
    // `RUST_LOG`, when set, overrides the flags.
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| {
        EnvFilter::default().add_directive(level(context.verbose, context.quiet).into())
    });
    let subscriber = tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_ansi(false)
        .with_writer(move || shared.clone())
        .finish();
    let _guard = tracing::subscriber::set_default(subscriber);
    match command.run(&mut context) {
        Ok(code) => code,
        Err(e) => {
            tracing::error!(error = %e, "fatal");
            ExitCode::FAILURE
        }
    }
}

/// The diagnostics level of `--verbose` given `verbose` times, or of `--quiet`.
fn level(verbose: u8, quiet: bool) -> LevelFilter {
    match (quiet, verbose) {
        (true, _) => LevelFilter::ERROR,
        (false, 0) => LevelFilter::WARN,
        (false, 1) => LevelFilter::INFO,
        (false, 2) => LevelFilter::DEBUG,
        (false, _) => LevelFilter::TRACE,
    }
}

/// The stderr handed to `run`, shared by the context and the diagnostics.
#[derive(Clone)]
struct SharedWriter(Arc<Mutex<Box<dyn Write + Send>>>);

impl Write for SharedWriter {
    fn write(&mut self, buffer: &[u8]) -> std::io::Result<usize> {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .write(buffer)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .flush()
    }
}

/// The help of a parent given options but no command, as clap prints it for a bare parent
/// (nested-cli task 1.4). The root keeps clap's usage error.
fn parent_help(error: &clap::Error) -> Option<StyledStr> {
    if error.kind() != ErrorKind::MissingSubcommand {
        return None;
    }
    let Some(ContextValue::String(name)) = error.get(ContextKind::InvalidSubcommand) else {
        return None;
    };
    let mut root = Cli::command();
    root.build();
    let mut parent = &mut root;
    let mut words = name.split(' ').skip(1).peekable();
    words.peek()?;
    for word in words {
        parent = parent.find_subcommand_mut(word)?;
    }
    Some(parent.render_help())
}

/// The root parser's command tree, for tests that walk it (nested-cli task 1.4).
#[must_use]
pub fn command() -> clap::Command {
    Cli::command()
}

#[cfg(test)]
mod tests {
    use tracing_subscriber::filter::LevelFilter;

    #[test]
    fn the_flags_map_to_a_level() {
        assert_eq!(super::level(0, false), LevelFilter::WARN);
        assert_eq!(super::level(1, false), LevelFilter::INFO);
        assert_eq!(super::level(2, false), LevelFilter::DEBUG);
        assert_eq!(super::level(3, false), LevelFilter::TRACE);
        assert_eq!(super::level(0, true), LevelFilter::ERROR);
    }
}
