//! The family table: one row per family, listing its verbs, from which the `object` subtree and
//! its dispatch follow (nested-cli task 5.1; nested-cli design D4; nested-cli design D17).

use dpaa2_api::core::family::Family;

use super::dispatch;
use super::families;
use super::identity::Identity;
use super::read_back::{self, Reading};
use crate::board::BoardProvider;
use crate::commands::{CommandResult, Outcome};
use crate::context::Context;

/// `families!(family: [verb, ...], ...)` makes the enclosing module the `object` parent. A row
/// names a module under `families` that holds `FAMILY` and `Objects`, the type that implements
/// each verb the row lists; a verb is a module of `dispatch` named by its word. The family is
/// the subcommand named by its firmware name, and its verbs are its subcommands. `ROWS` keeps
/// the rows as data. Led by `product`, the table also writes `run_on_object`, which reads an
/// object of any row's family around an act; it needs a row for every family.
macro_rules! families {
    (product $($family:ident: [$($verb:ident),* $(,)?]),* $(,)?) => {
        families!($($family: [$($verb),*]),*);

        /// Runs `act` between two reads of `object`, each as the object's own family reads it,
        /// and concludes its answer (object-mutations design D2).
        pub(crate) fn run_on_object<A: read_back::Act, P: BoardProvider>(
            object: Identity,
            act: A,
            context: &mut Context<'_, P>,
        ) -> CommandResult {
            let before = Reading::Object(object);
            match object.object.family() {
                $(families::$family::FAMILY => {
                    read_back::run::<families::$family::Objects, A, P>(before, act, context)
                        .map(|outcome| Outcome::conclude(outcome, context))
                })*
            }
        }
    };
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
            $(#[command(name = families::$family::FAMILY.as_str())]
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
                $($verb(dispatch::$verb::Arguments<families::$family::Objects>),)*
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

// The fake families' table reaches the macro by path.
#[cfg(test)]
pub(super) use families as family_table;

families! {
    product
    dprc: [list, show, create, destroy, assign, unassign, config, bind, unbind],
    dpni: [list, show, create, destroy, connect, disconnect, config, bind, unbind],
    dpmac: [list, show, config],
    dpbp: [list, show, create, destroy, config],
    dpio: [list, show, create, destroy, config],
    dpcon: [list, show, create, destroy, config],
    dpmcp: [list, show, create, destroy, config],
    dpseci: [list, show, create, destroy, config],
    dpsw: [list, show, create, destroy, connect, disconnect, config, unbind],
    dpdmux: [list, show, create, destroy, connect, disconnect, config, unbind],
    dpaiop: [list],
    dpci: [list, show, create, destroy, connect, disconnect, config],
    dpdcei: [list, show, create, destroy, config],
    dpdmai: [list, show, create, destroy, config],
    dprtc: [list, show, create, destroy, config, unbind],
    dpdbg: [list, show, create, destroy, config],
}
