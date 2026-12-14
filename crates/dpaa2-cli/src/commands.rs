//! The commands table: one row per command, from which the parser and the dispatch follow
//! (nested-cli task 1.4; nested-cli design D17).
//!
//! A command module exposes `Arguments` (its clap arguments) and
//! `run(arguments: &Arguments, context: &mut Context<'_, P>) -> CommandResult`.
//! A row is `Variant => module`, with optional `#[command(...)]` attributes in front.

use std::process::ExitCode;

use dpaa2_api::core::error::Error;

/// What every command's run returns; typed reports replace it at nested-cli task 2.1.
pub(crate) type CommandResult = Result<ExitCode, Error>;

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
                    $(Self::$variant(ref arguments) => $module::run(arguments, context),)*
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
    use crate::context::Context;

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
        };
        let (mut stdout, mut stderr) = (Vec::new(), Vec::new());
        let mut context = Context::new(options, NoBoard, &mut stdout, &mut stderr);
        let code = root.command.run(&mut context).unwrap();
        assert_eq!(format!("{code:?}"), format!("{:?}", ExitCode::from(7)));
    }
}
