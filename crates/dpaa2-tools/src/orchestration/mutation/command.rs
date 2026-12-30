//! The mutation as a typestate: an object read before the acts is the only way to issue them,
//! and issuing them answers with the verdict (object-mutations design D2;
//! object-mutations design D4).
//!
//! The acts stop at the first failure and nothing is undone; the read after says what stands.

use dpaa2_api::contract::{ActError, McControl};
use dpaa2_api::core::error::Error;
use dpaa2_api::core::model::{DprcId, ObjectRef};

use super::verdict::{Expectation, Reading, Verdict, judge};

/// Reads the object a mutation acts on, before its acts and after them.
pub trait Reader {
    /// What one read holds; two reads are compared by equality.
    type Value: PartialEq;
    /// Why a read could not be taken.
    type Error;

    /// Reads the object before the acts.
    ///
    /// # Errors
    /// The read could not be taken.
    fn read_before(&self) -> Result<Reading<Self::Value>, Self::Error>;

    /// Reads the object after the acts: the object the verb created when it created one.
    ///
    /// # Errors
    /// The read could not be taken.
    fn read_after(&self, created: Option<ObjectRef>) -> Result<Reading<Self::Value>, Self::Error>;
}

/// The object as read before the acts: the one state the acts can be issued from.
pub struct Observed<R: Reader> {
    reader: R,
    before: Reading<R::Value>,
}

impl<R: Reader> Observed<R> {
    /// Takes the read before through `reader`.
    ///
    /// # Errors
    /// The read before could not be taken: the mutation's own error, never a verdict.
    pub fn read(reader: R) -> Result<Self, R::Error> {
        let before = reader.read_before()?;
        Ok(Self { reader, before })
    }

    /// Issues the verb's `acts` once, in order, then reads again and judges against what the
    /// verb expects of presence. A missing object is `Absent`: no act is sent and no read is
    /// taken after.
    pub fn issue(
        self,
        expectation: Expectation,
        acts: impl FnOnce() -> Result<Option<ObjectRef>, ActError>,
    ) -> Verdict<R::Value, R::Error> {
        if self.before == Reading::Missing {
            return Verdict::Absent;
        }
        let acted = acts();
        let after = self
            .reader
            .read_after(acted.as_ref().ok().copied().flatten());
        judge(self.before, acted.map(|_| ()), after, expectation)
    }
}

/// Whether a container's listing holds an object, with no attribute: the read the library
/// ships for a caller without its own (object-mutations design D2).
pub struct Listing<'a, M: ?Sized> {
    mc: &'a M,
    container: Option<DprcId>,
    object: ObjectRef,
}

impl<'a, M: McControl + ?Sized> Listing<'a, M> {
    /// Reads whether `container`, the root when `None`, lists `object`.
    #[must_use]
    pub fn new(mc: &'a M, container: Option<DprcId>, object: ObjectRef) -> Self {
        Self {
            mc,
            container,
            object,
        }
    }

    fn holds(&self, object: ObjectRef) -> Result<Reading<()>, Error> {
        let listed = self
            .mc
            .observe_objects(self.container)?
            .iter()
            .any(|row| row.object == object);
        Ok(if listed {
            Reading::Held(())
        } else {
            Reading::Missing
        })
    }
}

impl<M: McControl + ?Sized> Reader for Listing<'_, M> {
    type Value = ();
    type Error = Error;

    fn read_before(&self) -> Result<Reading<()>, Error> {
        self.holds(self.object)
    }

    fn read_after(&self, created: Option<ObjectRef>) -> Result<Reading<()>, Error> {
        self.holds(created.unwrap_or(self.object))
    }
}

#[cfg(test)]
mod tests {
    use std::cell::{Cell, RefCell};

    use dpaa2_api::contract::Acting;
    use dpaa2_api::contract::fake::FakeBackend;
    use dpaa2_api::core::family::Family;
    use dpaa2_api::families::pool_lifecycle::{ObservedPoolObject, RawLabel};

    use super::*;

    /// One object whose value the acts change; `None` is not listed.
    #[derive(Default)]
    struct Board {
        value: Cell<Option<u32>>,
        reads: Cell<u32>,
        before_fails: bool,
        after_fails: bool,
        created: RefCell<Vec<Option<ObjectRef>>>,
    }

    impl Board {
        fn holding(value: u32) -> Self {
            Self {
                value: Cell::new(Some(value)),
                ..Self::default()
            }
        }

        fn read(&self, fails: bool) -> Result<Reading<u32>, &'static str> {
            self.reads.set(self.reads.get() + 1);
            if fails {
                return Err("unreadable");
            }
            Ok(self.value.get().map_or(Reading::Missing, Reading::Held))
        }
    }

    impl Reader for &Board {
        type Value = u32;
        type Error = &'static str;

        fn read_before(&self) -> Result<Reading<u32>, &'static str> {
            self.read(self.before_fails)
        }

        fn read_after(&self, created: Option<ObjectRef>) -> Result<Reading<u32>, &'static str> {
            self.created.borrow_mut().push(created);
            self.read(self.after_fails)
        }
    }

    fn refused() -> ActError {
        ActError::from(Error::Backend("refused".to_owned()))
    }

    fn issue(
        board: &Board,
        expectation: Expectation,
        acts: impl FnOnce() -> Result<Option<ObjectRef>, ActError>,
    ) -> Verdict<u32, &'static str> {
        Observed::read(board)
            .expect("the read before is taken")
            .issue(expectation, acts)
    }

    #[test]
    fn a_missing_object_is_absent_and_nothing_is_sent_or_read_after() {
        let board = Board::default();
        let sent = Cell::new(false);
        let verdict = issue(&board, Expectation::ShowsEither, || {
            sent.set(true);
            Ok(None)
        });
        assert!(matches!(verdict, Verdict::Absent));
        assert!(!sent.get());
        assert_eq!(board.reads.get(), 1);
    }

    #[test]
    fn a_failed_read_before_is_the_readers_error() {
        let board = Board {
            before_fails: true,
            ..Board::holding(1)
        };
        assert!(matches!(Observed::read(&board), Err("unreadable")));
    }

    #[test]
    fn accepted_acts_the_read_after_agrees_with_are_done() {
        let board = Board::default();
        let created = ObjectRef::new(Family::Dpbp, 7);
        board.value.set(Some(1));
        let verdict = issue(&board, Expectation::ShowsHeld, || {
            board.value.set(Some(2));
            Ok(Some(created))
        });
        assert!(matches!(
            verdict,
            Verdict::Done {
                after: Reading::Held(2)
            }
        ));
        assert_eq!(*board.created.borrow(), [Some(created)]);
    }

    #[test]
    fn an_accepted_destroy_that_still_lists_the_object_is_contradicted() {
        let board = Board::holding(1);
        let verdict = issue(&board, Expectation::ShowsMissing, || Ok(None));
        assert!(matches!(
            verdict,
            Verdict::Contradicted {
                after: Reading::Held(1)
            }
        ));
    }

    #[test]
    fn a_refused_act_that_changed_nothing_is_refused_unchanged() {
        let board = Board::holding(1);
        let verdict = issue(&board, Expectation::ShowsEither, || Err(refused()));
        assert!(matches!(verdict, Verdict::RefusedUnchanged { .. }));
        assert_eq!(*board.created.borrow(), [None]);
    }

    #[test]
    fn a_refused_act_that_changed_the_object_is_failed_changed() {
        let board = Board::holding(1);
        let verdict = issue(&board, Expectation::ShowsEither, || {
            board.value.set(Some(2));
            Err(refused())
        });
        assert!(matches!(
            verdict,
            Verdict::FailedChanged {
                before: Reading::Held(1),
                after: Reading::Held(2),
                ..
            }
        ));
    }

    #[test]
    fn a_read_after_that_cannot_be_taken_is_unreadable() {
        let accepted = Board {
            after_fails: true,
            ..Board::holding(1)
        };
        let verdict = issue(&accepted, Expectation::ShowsEither, || Ok(None));
        assert!(matches!(
            verdict,
            Verdict::Unreadable {
                error: None,
                read: "unreadable"
            }
        ));
        let failed = Board {
            after_fails: true,
            ..Board::holding(1)
        };
        let verdict = issue(&failed, Expectation::ShowsEither, || Err(refused()));
        assert!(matches!(
            verdict,
            Verdict::Unreadable {
                error: Some(_),
                read: "unreadable"
            }
        ));
    }

    #[test]
    fn a_failed_second_act_never_undoes_the_first() {
        let board = Board::holding(1);
        let calls = RefCell::new(Vec::new());
        let first = || {
            calls.borrow_mut().push("config");
            board.value.set(Some(2));
            Ok::<_, ActError>(())
        };
        let second = || {
            calls.borrow_mut().push("bind");
            Err::<(), _>(refused())
        };
        let verdict = issue(&board, Expectation::ShowsEither, || {
            first()?;
            second()?;
            Ok(None)
        });
        assert_eq!(*calls.borrow(), ["config", "bind"]);
        assert!(matches!(
            verdict,
            Verdict::FailedChanged {
                before: Reading::Held(1),
                after: Reading::Held(2),
                ..
            }
        ));
    }

    fn pool_object(ordinal: u32) -> ObservedPoolObject {
        ObservedPoolObject {
            object: ObjectRef::new(Family::Dpbp, ordinal),
            label: RawLabel::from(""),
            plugged: true,
            drawn: false,
        }
    }

    #[test]
    fn a_listed_pool_object_destroyed_on_the_fake_is_done() {
        let fake = FakeBackend::new().with_pool_object(DprcId::ROOT, pool_object(3));
        let object = ObjectRef::new(Family::Dpbp, 3);
        let acting = Acting::new(&fake);
        let verdict = Observed::read(Listing::new(&fake, None, object))
            .expect("the listing is read")
            .issue(Expectation::ShowsMissing, || {
                acting.pool_destroy(&object)?;
                Ok(None)
            });
        assert!(matches!(
            verdict,
            Verdict::Done {
                after: Reading::Missing
            }
        ));
    }

    #[test]
    fn destroying_an_unlisted_object_on_the_fake_is_absent() {
        let fake = FakeBackend::new().with_pool_object(DprcId::ROOT, pool_object(3));
        let object = ObjectRef::new(Family::Dpbp, 4);
        let acting = Acting::new(&fake);
        let listed = fake.observe_objects(None).expect("listing");
        let verdict = Observed::read(Listing::new(&fake, None, object))
            .expect("the listing is read")
            .issue(Expectation::ShowsMissing, || {
                acting.pool_destroy(&object)?;
                Ok(None)
            });
        assert!(matches!(verdict, Verdict::Absent));
        assert_eq!(fake.observe_objects(None).expect("listing"), listed);
    }

    #[test]
    fn a_refused_unplug_on_the_fake_is_refused_unchanged_and_names_its_act() {
        let fake = FakeBackend::new().with_in_use_pool_object(DprcId::ROOT, pool_object(3));
        let object = ObjectRef::new(Family::Dpbp, 3);
        let acting = Acting::new(&fake);
        let verdict = Observed::read(Listing::new(&fake, None, object))
            .expect("the listing is read")
            .issue(Expectation::ShowsEither, || {
                acting.dprc_assign(DprcId::ROOT, object, None, Some(false))?;
                Ok(None)
            });
        let Verdict::RefusedUnchanged { error, after } = verdict else {
            panic!("expected a refused, unchanged verdict, got {verdict:?}");
        };
        assert_eq!(after, Reading::Held(()));
        assert!(error.act.is_some());
    }
}
