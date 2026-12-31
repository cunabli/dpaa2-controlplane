//! Command-line frontend for DPAA2 provisioning: the text the `dpaa2ctl` binary prints.

pub mod board;
pub mod cli;
mod commands;
mod configuration;
pub mod context;
pub mod error;
mod help;
mod intent;
mod mc;
mod object;
pub mod report;
mod systemd;
mod trace;
#[cfg(feature = "board-witness")]
mod witness;

use std::ffi::OsString;
use std::io::Write;
use std::sync::{Arc, Mutex, PoisonError};

use clap::builder::StyledStr;
use clap::error::{ContextKind, ContextValue, ErrorKind};
use clap::{CommandFactory, FromArgMatches, ValueEnum};
use tracing_subscriber::EnvFilter;
use tracing_subscriber::filter::LevelFilter;

use crate::board::BoardProvider;
use crate::cli::Cli;
use crate::context::Context;
use crate::error::exit::Exit;
use crate::report::Format;
use crate::report::color::{self, ColorChoice, TerminalFacts};

/// Runs one `dpaa2ctl` invocation: parses `arguments`, then runs the command on the board
/// `provider` seats, if the command needs one (nested-cli task 1.4; nested-cli design D2).
/// Help, version and usage errors go to the two streams and never ask for a board.
/// Diagnostics go to `stderr` for this invocation only (nested-cli task 2.1; nested-cli design D9).
/// The `terminal` facts decide color with `--color` (nested-cli task 2.2; nested-cli design D10).
/// A command's failure is written here, and only here (nested-cli task 2.4; nested-cli design D7).
pub fn run<I, T, P>(
    arguments: I,
    terminal: &TerminalFacts,
    provider: P,
    stdout: &mut dyn Write,
    mut stderr: impl Write + Send + 'static,
) -> Exit
where
    I: IntoIterator<Item = T>,
    T: Into<OsString> + Clone,
    P: BoardProvider,
{
    let arguments: Vec<OsString> = arguments.into_iter().map(Into::into).collect();
    let parsed = command()
        .try_get_matches_from(&arguments)
        .and_then(|matches| {
            Cli::from_arg_matches(&matches).map_err(|error| error.format(&mut matched(&matches)))
        });
    let cli = match parsed {
        Ok(cli) => cli,
        Err(error) => return usage_error(&error, &arguments, terminal, stdout, &mut stderr),
    };
    let Cli {
        mut global,
        command,
    } = cli;
    // `--explain` stands alone and never asks for a board (nested-cli task 2.4; nested-cli design D7).
    let command = match (global.explain.take(), command) {
        (None, Some(command)) => command,
        (Some(entry), None) => {
            let colored = color::colored(
                global.color,
                global.format,
                terminal.stdout_is_terminal,
                terminal,
            );
            // A closed stdout ends quietly, as a command's report does.
            return match report::write(entry, global.format, colored, stdout) {
                Ok(()) => Exit::Done,
                Err(_) => Exit::No,
            };
        }
        (Some(_), Some(_)) => {
            let error = crate::command().error(
                ErrorKind::ArgumentConflict,
                help::invalid(help::ROOT, None, "explain_alone", &[]),
            );
            return usage_error(&error, &arguments, terminal, stdout, &mut stderr);
        }
        (None, None) => {
            let error = crate::command().error(
                ErrorKind::MissingSubcommand,
                help::invalid(help::ROOT, None, "command_required", &[]),
            );
            return usage_error(&error, &arguments, terminal, stdout, &mut stderr);
        }
    };
    // A failure is written to stderr in table form, so stderr decides its color.
    let error_color = color::colored(
        global.color,
        Format::Table,
        terminal.stderr_is_terminal,
        terminal,
    );
    // A malformed hold refuses before any command (R23; ADR-0024).
    #[cfg(feature = "board-witness")]
    let hold = match witness::hold(terminal.test_hold.as_deref()) {
        Ok(hold) => hold,
        Err(failure) => return failure.write(global.format, error_color, stdout, &mut stderr),
    };
    let shared = SharedWriter(Arc::new(Mutex::new(Box::new(stderr))));
    let mut context_stderr = shared.clone();
    let mut context = Context::new(global, terminal, provider, stdout, &mut context_stderr);
    #[cfg(feature = "board-witness")]
    {
        context.hold = hold;
    }
    // `RUST_LOG`, when set, overrides the flags.
    let filter = terminal
        .rust_log
        .as_deref()
        .and_then(|directives| EnvFilter::try_new(directives).ok())
        .unwrap_or_else(|| {
            EnvFilter::default().add_directive(level(context.verbose, context.quiet).into())
        });
    let subscriber = tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_ansi(false)
        .with_writer(move || shared.clone())
        .finish();
    let _guard = tracing::subscriber::set_default(subscriber);
    match command.run(&mut context) {
        Ok(exit) => exit,
        Err(failure) => failure.write(context.format, error_color, context.stdout, context.stderr),
    }
}

/// Writes a help page or usage `error` to the stream clap names, colored by the `--color` in
/// raw `arguments`, and gives clap's exit: done for help and version, else a usage error.
fn usage_error<'a>(
    error: &clap::Error,
    arguments: &[OsString],
    terminal: &TerminalFacts,
    stdout: &'a mut dyn Write,
    stderr: &'a mut dyn Write,
) -> Exit {
    let text = parent_help(error).unwrap_or_else(|| error.render());
    let (stream, is_terminal) = if error.use_stderr() {
        (stderr, terminal.stderr_is_terminal)
    } else {
        (stdout, terminal.stdout_is_terminal)
    };
    let choice = color_argument(arguments);
    let colored = color::colored(choice, Format::Table, is_terminal, terminal);
    // A closed stream is ignored, as clap's own exit does.
    let _ = if colored {
        write!(stream, "{}", text.ansi())
    } else {
        write!(stream, "{text}")
    };
    if error.exit_code() == 0 {
        Exit::Done
    } else {
        Exit::Usage
    }
}

/// The `--color` choice in raw `arguments`, for help and usage errors, which clap renders before
/// the options are parsed; the last one given wins, as in parsing.
fn color_argument(arguments: &[OsString]) -> ColorChoice {
    let mut choice = ColorChoice::Auto;
    for (index, argument) in arguments.iter().enumerate() {
        let value = match argument.to_str() {
            Some("--color") => arguments.get(index + 1).and_then(|next| next.to_str()),
            Some(argument) => argument.strip_prefix("--color="),
            None => None,
        };
        if let Some(given) = value.and_then(|value| ColorChoice::from_str(value, false).ok()) {
            choice = given;
        }
    }
    choice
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
    let mut root = command();
    root.build();
    let mut parent = &mut root;
    let mut words = name.split(' ').skip(1).peekable();
    words.peek()?;
    for word in words {
        parent = parent.find_subcommand_mut(word)?;
    }
    Some(parent.render_help())
}

/// The command `matches` ends at, taken from the built tree so its usage line names its whole
/// path.
fn matched(matches: &clap::ArgMatches) -> clap::Command {
    let mut root = command();
    root.build();
    let mut leaf = root;
    let mut matches = matches;
    while let Some((name, inner)) = matches.subcommand() {
        let Some(child) = leaf.find_subcommand(name).cloned() else {
            break;
        };
        leaf = child;
        matches = inner;
    }
    leaf
}

/// The root parser's command tree with its help filled from the catalogue: what parsing, help
/// and usage errors use, and what tests walk (nested-cli task 1.4; ADR-0029).
#[must_use]
pub fn command() -> clap::Command {
    help::fill(Cli::command())
}

/// The family table's rows: each family under `object` and the words of its verbs, for the test
/// that holds the table to the library (nested-cli task 5.1; nested-cli design D4).
#[must_use]
pub fn object_families() -> &'static [(dpaa2_api::core::family::Family, &'static [&'static str])] {
    object::ROWS
}

#[cfg(test)]
mod tests {
    use std::ffi::OsString;

    use tracing_subscriber::filter::LevelFilter;

    use crate::report::color::ColorChoice;

    #[test]
    fn the_color_argument_is_found_before_parsing() {
        let choice = |arguments: &[&str]| {
            let arguments: Vec<OsString> = arguments.iter().map(OsString::from).collect();
            super::color_argument(&arguments)
        };
        assert_eq!(choice(&["dpaa2ctl", "--help"]), ColorChoice::Auto);
        assert_eq!(
            choice(&["dpaa2ctl", "--color", "always", "--help"]),
            ColorChoice::Always
        );
        assert_eq!(
            choice(&["dpaa2ctl", "mc", "--color=never"]),
            ColorChoice::Never
        );
        assert_eq!(
            choice(&["dpaa2ctl", "--color=always", "--color", "never"]),
            ColorChoice::Never
        );
        assert_eq!(choice(&["dpaa2ctl", "--color", "pink"]), ColorChoice::Auto);
        assert_eq!(choice(&["dpaa2ctl", "--color"]), ColorChoice::Auto);
    }

    #[test]
    fn the_flags_map_to_a_level() {
        assert_eq!(super::level(0, false), LevelFilter::WARN);
        assert_eq!(super::level(1, false), LevelFilter::INFO);
        assert_eq!(super::level(2, false), LevelFilter::DEBUG);
        assert_eq!(super::level(3, false), LevelFilter::TRACE);
        assert_eq!(super::level(0, true), LevelFilter::ERROR);
    }
}
