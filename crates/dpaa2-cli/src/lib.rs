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
mod systemd;

use std::ffi::OsString;
use std::io::Write;
use std::process::ExitCode;

use clap::builder::StyledStr;
use clap::error::{ContextKind, ContextValue, ErrorKind};
use clap::{CommandFactory, Parser};

use crate::board::BoardProvider;
use crate::cli::Cli;
use crate::context::Context;

/// Runs one `dpaa2ctl` invocation: parses `arguments`, then runs the command on the board
/// `provider` seats, if the command needs one (nested-cli task 1.4; nested-cli design D2).
/// Help, version and usage errors go to the two streams and never ask for a board.
pub fn run<I, T, P>(
    arguments: I,
    provider: P,
    stdout: &mut dyn Write,
    stderr: &mut dyn Write,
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
    let mut context = Context::new(global, provider, stdout, stderr);
    match command.run(&mut context) {
        Ok(code) => code,
        Err(e) => {
            tracing::error!(error = %e, "fatal");
            ExitCode::FAILURE
        }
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
