//! The code every family shares, written once per verb: seat the board, call the family's
//! verb on it and hand back its report or its failure (nested-cli task 5.1; nested-cli design D4).
//!
//! The family table names a verb's module here by the verb's word, so a verb module is named
//! as the verb is typed.

use dpaa2_api::core::family::Family;

/// The help line of a family under `object`.
pub(crate) fn about(family: Family) -> String {
    format!("Read the {family} objects of the board.")
}

/// `object <family> list`.
pub(crate) mod list {
    use std::process::ExitCode;

    use dpaa2_api::contract::{KernelControl, McControl};
    use dpaa2_api::core::error::Error;
    use dpaa2_api::core::family::Family;
    use dpaa2_trace::CaptureSource;

    use super::super::verbs::List;
    use crate::board::{BoardProvider, BoardVisitor};
    use crate::context::Context;
    use crate::error::report::Failure;

    /// The arguments of family `F`'s `list`.
    pub(crate) type Arguments<F> = <F as List>::Arguments;

    /// The verb's help line for `family`.
    pub(crate) fn about(family: Family) -> String {
        format!("List the {family} objects a container holds.")
    }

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
    use dpaa2_api::core::family::Family;
    use dpaa2_trace::CaptureSource;

    use super::super::verbs::Show;
    use crate::board::{BoardProvider, BoardVisitor};
    use crate::context::Context;
    use crate::error::report::Failure;

    /// The arguments of family `F`'s `show`.
    pub(crate) type Arguments<F> = <F as Show>::Arguments;

    /// The verb's help line for `family`.
    pub(crate) fn about(family: Family) -> String {
        format!("Show one {family} object as the board reports it.")
    }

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
