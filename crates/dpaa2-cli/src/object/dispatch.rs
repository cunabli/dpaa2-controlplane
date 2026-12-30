//! The code every family shares, written once per verb: seat the board, call the family's
//! verb on it and hand back its report or its failure (nested-cli task 5.1; nested-cli design D4).
//!
//! The family table names a verb's module here by the verb's word, so a verb module is named
//! as the verb is typed. A mutating verb's module runs the family's act between two reads of
//! the board (object-mutations design D2).

use dpaa2_api::core::family::Family;
use dpaa2_api::core::model::{DprcId, ObjectRef};

use super::identity::Identity;

/// `object <family> list`.
pub(crate) mod list {
    use std::process::ExitCode;

    use dpaa2_api::contract::{KernelControl, McControl};
    use dpaa2_api::core::error::Error;
    use dpaa2_trace::CaptureSource;

    use super::super::verbs::List;
    use crate::board::{BoardProvider, BoardVisitor};
    use crate::context::Context;
    use crate::error::report::Failure;

    /// The arguments of family `F`'s `list`.
    pub(crate) type Arguments<F> = <F as List>::Arguments;

    /// Runs family `F`'s `list` on the seated board.
    pub(crate) fn run<F: List, P: BoardProvider>(
        arguments: &F::Arguments,
        context: &mut Context<'_, P>,
    ) -> Result<F::Report, Failure> {
        let mut answer = None;
        let _ = context.seat(Reading::<F> {
            arguments,
            answer: &mut answer,
        })?;
        answer.expect("a seated board is read")
    }

    /// The read, run once the board is seated; it leaves the answer in `answer`.
    struct Reading<'a, F: List> {
        arguments: &'a F::Arguments,
        answer: &'a mut Option<Result<F::Report, Failure>>,
    }

    impl<F: List> BoardVisitor for Reading<'_, F> {
        fn visit<M: McControl + CaptureSource, K: KernelControl>(
            self,
            mc: M,
            _kernel: K,
        ) -> Result<ExitCode, Error> {
            *self.answer = Some(F::list(&mc, self.arguments));
            Ok(ExitCode::SUCCESS)
        }
    }
}

/// `object <family> show <OBJECT>`.
pub(crate) mod show {
    use std::path::Path;
    use std::process::ExitCode;

    use dpaa2_api::contract::{KernelControl, McControl, WireRead};
    use dpaa2_api::core::error::Error;
    use dpaa2_trace::CaptureSource;

    use super::super::verbs::Show;
    use crate::board::{BoardProvider, BoardVisitor};
    use crate::context::Context;
    use crate::error::report::Failure;

    /// The arguments of family `F`'s `show`.
    pub(crate) type Arguments<F> = <F as Show>::Arguments;

    /// Runs family `F`'s `show` on the seated board.
    pub(crate) fn run<F: Show, P: BoardProvider>(
        arguments: &F::Arguments,
        context: &mut Context<'_, P>,
    ) -> Result<F::Report, Failure> {
        let mut answer = None;
        let _ = context.seat(Reading::<F> {
            arguments,
            root: &context.root,
            config: &context.config,
            answer: &mut answer,
        })?;
        answer.expect("a seated board is read")
    }

    /// The read, run once the board is seated; it leaves the answer in `answer`.
    struct Reading<'a, F: Show> {
        arguments: &'a F::Arguments,
        root: &'a str,
        config: &'a Path,
        answer: &'a mut Option<Result<F::Report, Failure>>,
    }

    impl<F: Show> BoardVisitor for Reading<'_, F> {
        fn visit<M: McControl + WireRead + CaptureSource, K: KernelControl>(
            self,
            mc: M,
            kernel: K,
        ) -> Result<ExitCode, Error> {
            *self.answer = Some(F::show(
                &mc,
                &kernel,
                self.arguments,
                self.root,
                self.config,
            ));
            Ok(ExitCode::SUCCESS)
        }
    }
}

/// `mutating_verbs!(verb: Trait, Reading(accessor => into); ...)` writes the module of each
/// verb that acts on the board: its arguments, and its run, which turns the arguments into the
/// library verb's operands, reads what `Reading` names for the object or container the library
/// trait's `accessor` gives, as `into` maps it, and runs the library's verb. A row written
/// `AnyFamily(accessor)` reads the object `accessor` gives as its own family reads it, whatever
/// the verb's family. A row's attributes go on both items.
macro_rules! mutating_verbs {
    (@run [$($attribute:tt)*] $trait:ident, AnyFamily($target:ident)) => {
        /// Runs family `F`'s verb between two reads of the object it acts on, as the object's
        /// own family reads it.
        $($attribute)*
        pub(crate) fn run<F: $trait, P: BoardProvider>(
            arguments: &F::Arguments,
            context: &mut Context<'_, P>,
        ) -> crate::commands::CommandResult {
            let operands = F::operands(arguments)?;
            let target = <F::Library as mutation::$trait>::$target(&operands);
            super::super::table::run_on_object(
                super::Identity::of(target),
                Issuing::<F>(&operands),
                context,
            )
        }
    };
    (@run [$($attribute:tt)*] $trait:ident, $reading:ident($target:ident => $into:expr)) => {
        /// Runs family `F`'s verb between two reads of the seated board.
        $($attribute)*
        pub(crate) fn run<F: $trait, P: BoardProvider>(
            arguments: &F::Arguments,
            context: &mut Context<'_, P>,
        ) -> super::super::read_back::Answered<F::Report> {
            let operands = F::operands(arguments)?;
            let target = <F::Library as mutation::$trait>::$target(&operands);
            let before = super::super::read_back::Reading::$reading(($into)(target));
            super::super::read_back::run::<F, _, P>(before, Issuing::<F>(&operands), context)
        }
    };
    ($($(#[$attribute:meta])* $verb:ident: $trait:ident, $reading:ident($($read:tt)*);)*) => {$(
        #[doc = concat!("`object <family> ", stringify!($verb), "`.")]
        pub(crate) mod $verb {
            use dpaa2_api::contract::{KernelControl, McControl, WireControl, WireRead};
            use dpaa2_tools::orchestration::mutation::{self, Reader, Verdict};

            use super::super::read_back::Act;
            use super::super::verbs::$trait;
            use crate::board::BoardProvider;
            use crate::context::Context;

            /// The arguments of family `F`'s verb.
            $(#[$attribute])*
            pub(crate) type Arguments<F> = <F as $trait>::Arguments;

            /// The operands of family `F`'s library verb.
            type Operands<F> = <<F as $trait>::Library as mutation::$trait>::Operands;

            mutating_verbs!(@run [$(#[$attribute])*] $trait, $reading($($read)*));

            /// The library's verb on the family's operands.
            struct Issuing<'a, F: $trait>(&'a Operands<F>);

            impl<F: $trait> Act for Issuing<'_, F> {
                fn act<R: Reader, M: McControl + WireRead + WireControl, K: KernelControl>(
                    self,
                    reader: R,
                    mc: &M,
                    kernel: &K,
                ) -> Result<Verdict<R::Value, R::Error>, R::Error> {
                    mutation::$verb::<F::Library, _, _, _>(reader, mc, kernel, self.0)
                }
            }
        }
    )*};
}

/// The container a create names, as the frontend reads it.
fn container(container: Option<DprcId>) -> Option<Identity> {
    container.map(|dprc| Identity::of(ObjectRef::new(Family::Dprc, dprc.into_inner())))
}

// Each row's attribute goes with the first family that offers the verb.
mutating_verbs! {
    create: Create, Container(container => super::container);
    destroy: Destroy, Listing(object => super::Identity::of);
    #[cfg_attr(not(test), expect(dead_code, reason = "no family offers this verb yet"))]
    connect: Connect, Object(object => super::Identity::of);
    #[cfg_attr(not(test), expect(dead_code, reason = "no family offers this verb yet"))]
    disconnect: Disconnect, Object(object => super::Identity::of);
    assign: Assign, AnyFamily(object);
    unassign: Unassign, AnyFamily(object);
    config: Config, Object(object => super::Identity::of);
    bind: Bind, Object(object => super::Identity::of);
    unbind: Unbind, Object(object => super::Identity::of);
}
