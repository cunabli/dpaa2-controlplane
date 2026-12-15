//! The commands table: one row per command, from which the parser and the dispatch follow
//! (nested-cli task 1.4; nested-cli design D17).
//!
//! A command module exposes `Arguments` (its clap arguments) and
//! `run(arguments: &Arguments, context: &mut Context<'_, P>) -> Result<O, Error>`, where `O` is
//! an [`Outcome`]: the command's report, never printed by the command itself
//! (nested-cli task 2.1; nested-cli design D3).
//! A row is `Variant => module`, with optional `#[command(...)]` attributes in front.

use std::process::ExitCode;

use dpaa2_api::core::error::Error;

use crate::context::Context;
use crate::report::{self, Report};

/// What a parent's run returns: the exit of the command it dispatched to.
pub(crate) type CommandResult = Result<ExitCode, Error>;

/// What a command's run hands back; the dispatch concludes it, the one place that writes.
pub(crate) trait Outcome {
    /// Writes the report, if any, in the invocation's format and gives the exit.
    fn conclude<P>(self, context: &mut Context<'_, P>) -> ExitCode;
}

/// A report on its own: the command succeeded.
impl<R: Report> Outcome for R {
    fn conclude<P>(self, context: &mut Context<'_, P>) -> ExitCode {
        (Some(self), ExitCode::SUCCESS).conclude(context)
    }
}

/// A report with its exit, for an answer that can be "no". No report means the board was
/// refused before the command ran, and the provider already said why.
impl<R: Report> Outcome for (Option<R>, ExitCode) {
    fn conclude<P>(self, context: &mut Context<'_, P>) -> ExitCode {
        let (report, code) = self;
        let Some(report) = report else { return code };
        // A closed stdout ends the command quietly.
        match report::write(&report, context.format, context.color, context.stdout) {
            Ok(()) => code,
            Err(_) => ExitCode::FAILURE,
        }
    }
}

/// An exit alone: a parent, or a flat command that printed its own output; the flat commands'
/// use goes at nested-cli task 5.9.
impl Outcome for ExitCode {
    fn conclude<P>(self, _context: &mut Context<'_, P>) -> ExitCode {
        self
    }
}

/// `commands!(parent: rows)` makes the enclosing module a parent: it declares each row's
/// module, its `Arguments` carry one of the rows' commands, and its `run` dispatches to it.
/// `commands!(@parent rows)` does the same without declaring the modules, for the unit test.
/// `commands!(rows)` alone generates the `Command` enum and its dispatch, as the root parser
/// uses it.
macro_rules! commands {
    (parent: $($(#[$attribute:meta])* $variant:ident => $module:ident),* $(,)?) => {
        $(mod $module;)*

        $crate::commands::commands!(@parent $($(#[$attribute])* $variant => $module),*);
    };
    (@parent $($rows:tt)*) => {
        #[derive(clap::Args, Debug)]
        pub(crate) struct Arguments {
            #[command(subcommand)]
            command: Command,
        }

        pub(crate) fn run<P: $crate::board::BoardProvider>(
            arguments: &Arguments,
            context: &mut $crate::context::Context<'_, P>,
        ) -> $crate::commands::CommandResult {
            arguments.command.run(context)
        }

        $crate::commands::commands!($($rows)*);
    };
    ($($(#[$attribute:meta])* $variant:ident => $module:ident),* $(,)?) => {
        #[derive(clap::Subcommand, Debug)]
        pub(crate) enum Command {
            $($(#[$attribute])* $variant($module::Arguments),)*
        }

        impl Command {
            // A parent with no command yet leaves `context` unused.
            #[allow(unused_variables)]
            pub(crate) fn run<P: $crate::board::BoardProvider>(
                &self,
                context: &mut $crate::context::Context<'_, P>,
            ) -> $crate::commands::CommandResult {
                match *self {
                    $(Self::$variant(ref arguments) => $module::run(arguments, context)
                        .map(|outcome| $crate::commands::Outcome::conclude(outcome, context)),)*
                }
            }
        }
    };
}

pub(crate) use commands;

#[cfg(test)]
mod tests {
    use std::process::ExitCode;

    use clap::Parser;
    use dpaa2_api::core::error::Error;

    use crate::board::{BoardProvider, BoardVisitor};
    use crate::cli::{GlobalOptions, SouthboundArg};
    use crate::commands::Outcome;
    use crate::context::Context;
    use crate::report::Format;
    use crate::report::color::{ColorChoice, TerminalFacts};

    mod dummy {
        use std::process::ExitCode;

        use crate::board::BoardProvider;
        use crate::commands::CommandResult;
        use crate::context::Context;

        #[derive(clap::Args, Debug)]
        pub(crate) struct Arguments {
            #[arg(long)]
            value: u8,
        }

        // The signature is the command contract, so the dummy keeps its `Result`.
        #[allow(clippy::unnecessary_wraps)]
        pub(crate) fn run<P: BoardProvider>(
            arguments: &Arguments,
            _context: &mut Context<'_, P>,
        ) -> CommandResult {
            Ok(ExitCode::from(arguments.value))
        }
    }

    mod parent {
        use super::dummy;

        crate::commands::commands!(@parent Dummy => dummy);
    }

    crate::commands::commands!(Parent => parent);

    #[derive(Parser, Debug)]
    struct Root {
        #[command(subcommand)]
        command: Command,
    }

    struct NoBoard;

    impl BoardProvider for NoBoard {
        fn seat<V: BoardVisitor>(
            &self,
            _container: &str,
            _southbound: SouthboundArg,
            _visitor: V,
        ) -> Result<ExitCode, Error> {
            panic!("the board was asked for");
        }
    }

    #[test]
    fn a_row_reaches_its_module_run() {
        let root = Root::try_parse_from(["test", "parent", "dummy", "--value", "7"]).unwrap();
        let options = GlobalOptions {
            config: "unused".into(),
            container: "dprc.1".into(),
            southbound: SouthboundArg::Ledger,
            format: Format::Table,
            color: ColorChoice::Auto,
            verbose: 0,
            quiet: false,
        };
        let (mut stdout, mut stderr) = (Vec::new(), Vec::new());
        let mut context = Context::new(
            options,
            &TerminalFacts::default(),
            NoBoard,
            &mut stdout,
            &mut stderr,
        );
        let code = root.command.run(&mut context).unwrap();
        assert_eq!(format!("{code:?}"), format!("{:?}", ExitCode::from(7)));
    }

    crate::report::report! {
        show Answer("answer", 1) { yes: bool }
    }

    /// A writer whose reader has gone.
    struct Closed;

    impl std::io::Write for Closed {
        fn write(&mut self, _buffer: &[u8]) -> std::io::Result<usize> {
            Err(std::io::ErrorKind::BrokenPipe.into())
        }

        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn conclude_writes_once_and_keeps_the_exit() {
        let options = || GlobalOptions {
            config: "unused".into(),
            container: "dprc.1".into(),
            southbound: SouthboundArg::Ledger,
            format: Format::Table,
            color: ColorChoice::Auto,
            verbose: 0,
            quiet: false,
        };
        let (mut stdout, mut stderr) = (Vec::new(), Vec::new());
        let mut context = Context::new(
            options(),
            &TerminalFacts::default(),
            NoBoard,
            &mut stdout,
            &mut stderr,
        );
        let code = (Some(Answer { yes: false }), ExitCode::from(1)).conclude(&mut context);
        let refused = (None::<Answer>, ExitCode::from(3)).conclude(&mut context);
        assert_eq!(format!("{code:?}"), format!("{:?}", ExitCode::from(1)));
        assert_eq!(format!("{refused:?}"), format!("{:?}", ExitCode::from(3)));
        assert_eq!(stdout, b"yes: no\n");

        let (mut closed, mut stderr) = (Closed, Vec::new());
        let mut context = Context::new(
            options(),
            &TerminalFacts::default(),
            NoBoard,
            &mut closed,
            &mut stderr,
        );
        let code = Answer { yes: true }.conclude(&mut context);
        assert_eq!(format!("{code:?}"), format!("{:?}", ExitCode::FAILURE));
    }
}
