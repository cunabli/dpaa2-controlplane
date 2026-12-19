//! The family table: one row per family, listing its verbs, from which the `object` subtree and
//! its dispatch follow (nested-cli task 5.1; nested-cli design D4; nested-cli design D17).

use dpaa2_api::core::family::Family;

use super::dispatch;
use super::families;
use crate::board::BoardProvider;
use crate::commands::{CommandResult, Outcome};
use crate::context::Context;

/// `families!(family: [verb, ...], ...)` makes the enclosing module the `object` parent. A row
/// names a module under `families` that holds `FAMILY` and `Objects`, the type that implements
/// each verb the row lists; a verb is a module of `dispatch` named by its word. The family is
/// the subcommand named by its firmware name, and its verbs are its subcommands. `ROWS` keeps
/// the rows as data.
macro_rules! families {
    ($($family:ident: [$($verb:ident),* $(,)?]),* $(,)?) => {
        #[derive(clap::Args, Debug)]
        pub(crate) struct Arguments {
            #[command(subcommand)]
            command: Command,
        }

        // A variant is named as its row is; the subcommand takes the firmware name.
        #[allow(non_camel_case_types)]
        #[derive(clap::Subcommand, Debug)]
        enum Command {
            $(#[command(
                name = families::$family::FAMILY.as_str(),
                about = dispatch::about(families::$family::FAMILY)
            )]
            $family {
                #[command(subcommand)]
                verb: $family::Verb,
            },)*
        }

        $(mod $family {
            use super::{dispatch, families};

            // A variant is named as the verb is typed.
            #[allow(non_camel_case_types)]
            #[derive(clap::Subcommand, Debug)]
            pub(super) enum Verb {
                $(#[command(about = dispatch::$verb::about(families::$family::FAMILY))]
                $verb(dispatch::$verb::Arguments<families::$family::Objects>),)*
            }
        })*

        /// Each row's family and the words of its verbs, in table order.
        pub(crate) const ROWS: &[(Family, &[&str])] =
            &[$((families::$family::FAMILY, &[$(stringify!($verb)),*])),*];

        /// Runs the verb of the family the arguments name.
        pub(crate) fn run<P: BoardProvider>(
            arguments: &Arguments,
            context: &mut Context<'_, P>,
        ) -> CommandResult {
            match arguments.command {
                $(Command::$family { ref verb } => match *verb {
                    $($family::Verb::$verb(ref arguments) => {
                        dispatch::$verb::run::<families::$family::Objects, P>(arguments, context)
                            .map(|outcome| Outcome::conclude(outcome, context))
                    })*
                },)*
            }
        }
    };
}

families! {
    dprc: [list, show],
    dpni: [list, show],
    dpmac: [list, show],
    dpbp: [list, show],
    dpio: [list, show],
    dpcon: [list, show],
    dpmcp: [list, show],
    dpseci: [list, show],
    dpsw: [list, show],
    dpdmux: [list, show],
    dpaiop: [list],
    dpci: [list, show],
    dpdcei: [list, show],
    dpdmai: [list, show],
    dprtc: [list, show],
    dpdbg: [list],
}
