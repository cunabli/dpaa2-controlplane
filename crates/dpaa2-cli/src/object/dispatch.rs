//! The code every family shares, written once per verb: seat the board, call the family's
//! verb on it and hand back its report or its failure (nested-cli task 5.1; nested-cli design D4).
//!
//! The family table names a verb's module here by the verb's word, so a verb module is named
//! as the verb is typed. A mutating verb's module runs the family's act between two reads of
//! the board (object-mutations design D2).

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

/// `mutating_verbs!(verb: Trait, Reading(accessor) => created; ...)` writes the module of each
/// verb that acts on the board: its arguments, and its run, which reads what `Reading` names for
/// the object or container the trait's `accessor` gives, issues the trait's act and maps its
/// value to the created object with `created`. A row's attributes go on both items.
macro_rules! mutating_verbs {
    ($($(#[$attribute:meta])* $verb:ident: $trait:ident, $reading:ident($target:ident) => $created:expr;)*) => {$(
        #[doc = concat!("`object <family> ", stringify!($verb), "`.")]
        pub(crate) mod $verb {
            use dpaa2_api::contract::{KernelControl, McControl, WireControl, WireRead};
            use dpaa2_api::core::error::Error;

            use super::super::identity::Identity;
            use super::super::read_back::{self, Act, Answered, Reading};
            use super::super::verbs::$trait;
            use crate::board::BoardProvider;
            use crate::context::Context;

            /// The arguments of family `F`'s verb.
            $(#[$attribute])*
            pub(crate) type Arguments<F> = <F as $trait>::Arguments;

            /// Runs family `F`'s verb between two reads of the seated board.
            $(#[$attribute])*
            pub(crate) fn run<F: $trait, P: BoardProvider>(
                arguments: &F::Arguments,
                context: &mut Context<'_, P>,
            ) -> Answered<F::Report> {
                let before = Reading::$reading(F::$target(arguments));
                read_back::run::<F, _, P>(before, Acting::<F>(arguments), context)
            }

            /// The family's act on the arguments.
            struct Acting<'a, F: $trait>(&'a F::Arguments);

            impl<F: $trait> Act for Acting<'_, F> {
                fn act<M: McControl + WireRead + WireControl, K: KernelControl>(
                    self,
                    mc: &M,
                    kernel: &K,
                    root: &str,
                ) -> Result<Option<Identity>, Error> {
                    F::$verb(mc, kernel, self.0, root).map($created)
                }
            }
        }
    )*};
}

// Each row's attribute goes with the first family that offers the verb.
mutating_verbs! {
    #[cfg_attr(not(test), expect(dead_code, reason = "no family offers this verb yet"))]
    create: Create, Container(container) => Some;
    #[cfg_attr(not(test), expect(dead_code, reason = "no family offers this verb yet"))]
    destroy: Destroy, Listing(object) => |()| None;
    #[cfg_attr(not(test), expect(dead_code, reason = "no family offers this verb yet"))]
    connect: Connect, Object(object) => |()| None;
    #[cfg_attr(not(test), expect(dead_code, reason = "no family offers this verb yet"))]
    disconnect: Disconnect, Object(object) => |()| None;
    #[cfg_attr(not(test), expect(dead_code, reason = "no family offers this verb yet"))]
    assign: Assign, Object(object) => |()| None;
    #[cfg_attr(not(test), expect(dead_code, reason = "no family offers this verb yet"))]
    unassign: Unassign, Object(object) => |()| None;
    #[cfg_attr(not(test), expect(dead_code, reason = "no family offers this verb yet"))]
    config: Config, Object(object) => |()| None;
    #[cfg_attr(not(test), expect(dead_code, reason = "no family offers this verb yet"))]
    bind: Bind, Object(object) => |()| None;
    #[cfg_attr(not(test), expect(dead_code, reason = "no family offers this verb yet"))]
    unbind: Unbind, Object(object) => |()| None;
}
