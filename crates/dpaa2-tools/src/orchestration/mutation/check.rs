//! The check an accepted act owes the board, the Rust image of `Check` and `checkAt` in
//! `models/orchestration/mutation.qnt` (object-mutations design D5).
//!
//! The backend accepting an act is not the act done: the act is done once a read shows what it
//! asked. An act the board does not show, or whose check read fails, fails that act.

use std::marker::PhantomData;

use dpaa2_api::contract::{ActError, ActVerb};
use dpaa2_api::core::error::Error;
use dpaa2_api::core::model::ObjectRef;

/// An act the backend accepted; only its check turns it into `Shown`. The model's `Checking`
/// phase.
#[must_use = "an accepted act is not done until its check shows it"]
pub struct Accepted<A> {
    verb: ActVerb,
    object: ObjectRef,
    act: PhantomData<A>,
}

/// The proof that the board shows what the act `A` asked: the model's `Shows` check taken and
/// found equal.
pub struct Shown<A>(PhantomData<A>);

/// The proof a verb answers with: every act it issued was shown, or left to the verdict. The
/// model's `settled` list once it equals the verb's acts.
pub struct Settled(());

/// What a check read found.
#[derive(Debug)]
pub enum Finding {
    /// The board shows what the act asked.
    Shows,
    /// The board differs from what the act asked, as the cause says.
    Differs(Error),
}

impl<A> Accepted<A> {
    /// The act `verb` on `object`; call only after the backend accepted it.
    pub fn new(verb: ActVerb, object: ObjectRef) -> Self {
        Self {
            verb,
            object,
            act: PhantomData,
        }
    }

    /// Judges the check read `finding`, the image of `checkAt`: the board showing the act
    /// proves it shown.
    ///
    /// # Errors
    /// The act, beside the cause, when the board differs or the check read failed.
    pub fn check(self, finding: Result<Finding, Error>) -> Result<Shown<A>, ActError> {
        match finding {
            Ok(Finding::Shows) => Ok(Shown(PhantomData)),
            Ok(Finding::Differs(cause)) | Err(cause) => {
                Err(ActError::checking(self.verb, self.object, cause))
            }
        }
    }

    /// Settles a create or a destroy, whose presence the verdict judges: the model's
    /// `LeftToVerdict` check.
    #[must_use]
    pub fn left_to_the_verdict(self) -> Settled {
        Settled(())
    }

    /// Settles an act whose attribute no backend reads back: the model's `NotReadable` check.
    /// Only for such an attribute; accepted is all the mutation can say of it.
    #[must_use]
    pub fn not_readable(self) -> Settled {
        Settled(())
    }
}

impl<A> Shown<A> {
    /// Settles the shown act.
    #[must_use]
    pub fn settled(self) -> Settled {
        Settled(())
    }
}

#[cfg(test)]
mod tests {
    use dpaa2_api::core::family::Family;

    use super::*;

    struct Override;

    fn accepted() -> Accepted<Override> {
        Accepted::new(ActVerb::Config, ObjectRef::new(Family::Dprc, 1))
    }

    fn failed(result: Result<Shown<Override>, ActError>) -> ActError {
        match result {
            Ok(_) => panic!("the check passed"),
            Err(error) => error,
        }
    }

    #[test]
    fn a_check_that_shows_the_act_proves_it_shown() {
        assert!(accepted().check(Ok(Finding::Shows)).is_ok());
    }

    #[test]
    fn a_board_that_differs_fails_the_act_with_the_cause_kept() {
        let error =
            failed(accepted().check(Ok(Finding::Differs(Error::Backend("differs".to_owned())))));
        assert_eq!(error.act.map(|act| act.verb), Some(ActVerb::Config));
        assert!(matches!(&error.cause, Error::Backend(detail) if detail == "differs"));
    }

    #[test]
    fn a_failed_check_read_fails_the_act_with_the_cause_kept() {
        let error = failed(accepted().check(Err(Error::Backend("read".to_owned()))));
        assert_eq!(error.act.map(|act| act.verb), Some(ActVerb::Config));
        assert!(matches!(&error.cause, Error::Backend(detail) if detail == "read"));
    }
}
