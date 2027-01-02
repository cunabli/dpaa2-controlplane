//! One trait per mutating object verb, and the entry that runs a family's verb as a mutation
//! (object-mutations design D1; object-mutations design D2; object-mutations design D5).
//!
//! A family implements a verb by issuing its acts on the backend ports, in order; the entry
//! reads the object around them and judges against what the verb expects of presence.

use dpaa2_api::contract::{ActError, KernelControl, McControl, WireControl, WireRead};
use dpaa2_api::core::model::{DprcId, ObjectRef};

use super::check::Settled;
use super::command::{Observed, Reader};
use super::verdict::{Expectation, Verdict};
use crate::orchestration::run::Run;

/// `create`: one new object of the family.
pub trait Create {
    /// What the verb acts with.
    type Operands;

    /// The container the operands name for the object, the root when `None`.
    fn container(operands: &Self::Operands) -> Option<DprcId>;

    /// Issues the create's acts on the ports of `run`, and gives the created object beside the
    /// proof that every act was settled.
    ///
    /// # Errors
    /// The act that failed, beside its cause; the acts before it are not undone.
    fn create<M: McControl + WireRead + WireControl, K: KernelControl>(
        run: &Run<M, K>,
        operands: &Self::Operands,
    ) -> Result<(ObjectRef, Settled), ActError>;
}

/// `object_verbs!(Trait::method; ...)` declares one trait per verb that acts on one object the
/// operands name.
macro_rules! object_verbs {
    ($($(#[$attribute:meta])* $verb:ident::$method:ident;)*) => {$(
        $(#[$attribute])*
        pub trait $verb {
            /// What the verb acts with.
            type Operands;

            /// The object the verb acts on, as the operands name it.
            fn object(operands: &Self::Operands) -> ObjectRef;

            /// Issues the verb's acts on the ports of `run`, in order, and answers with the proof
            /// that every act was settled.
            ///
            /// # Errors
            /// The act that failed, beside its cause; the acts before it are not undone.
            fn $method<M: McControl + WireRead + WireControl, K: KernelControl>(
                run: &Run<M, K>,
                operands: &Self::Operands,
            ) -> Result<Settled, ActError>;
        }
    )*};
}

object_verbs! {
    /// `destroy`: the object is destroyed.
    Destroy::destroy;
    /// `connect`: two endpoints are connected; the object is the first endpoint's.
    Connect::connect;
    /// `disconnect`: the connection the endpoint holds is broken.
    Disconnect::disconnect;
    /// `assign`: an object is moved into a container, plugged, or both.
    Assign::assign;
    /// `unassign`: an object is returned to the parent container.
    Unassign::unassign;
    /// `config`: attributes of the object are set.
    Config::config;
    /// `bind`: the object is handed to a driver.
    Bind::bind;
    /// `unbind`: the object is taken from its driver.
    Unbind::unbind;
}

/// `entries!(entry: Trait, Expectation => created; ...)` writes the entry of each verb: it
/// takes the read before through the reader, issues family `F`'s verb once, maps its value to
/// the created object with `created`, and judges against the verb's `Expectation`.
macro_rules! entries {
    ($($entry:ident: $verb:ident, $expectation:ident => $created:expr;)*) => {$(
        #[doc = concat!("Runs family `F`'s `", stringify!($entry), "` with `operands` on the ports")]
        /// of `run`, between two reads through `reader`.
        ///
        /// # Errors
        /// The read before could not be taken; no act was sent.
        pub fn $entry<
            F: $verb,
            R: Reader,
            M: McControl + WireRead + WireControl,
            K: KernelControl,
        >(
            reader: R,
            run: &Run<M, K>,
            operands: &F::Operands,
        ) -> Result<Verdict<R::Value, R::Error>, R::Error> {
            let observed = Observed::read(reader)?;
            Ok(observed.issue(Expectation::$expectation, || {
                F::$entry(run, operands).map($created)
            }))
        }
    )*};
}

entries! {
    create: Create, ShowsHeld => |(created, _)| Some(created);
    destroy: Destroy, ShowsMissing => |_| None;
    connect: Connect, ShowsEither => |_| None;
    disconnect: Disconnect, ShowsEither => |_| None;
    assign: Assign, ShowsEither => |_| None;
    unassign: Unassign, ShowsEither => |_| None;
    config: Config, ShowsEither => |_| None;
    bind: Bind, ShowsEither => |_| None;
    unbind: Unbind, ShowsEither => |_| None;
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use dpaa2_api::contract::fake::FakeBackend;
    use dpaa2_api::contract::{ActVerb, Acting};
    use dpaa2_api::core::family::Family;
    use dpaa2_api::core::types::ConstructName;
    use dpaa2_api::families::pool_lifecycle::{ObservedPoolObject, RawLabel};

    use super::super::check::Accepted;
    use super::super::command::Listing;
    use super::super::verdict::Reading;
    use super::*;

    thread_local! {
        /// How many verbs the fake family issued on this thread.
        static ISSUED: Cell<usize> = const { Cell::new(0) };
    }

    /// A pool family whose verbs can lose what they act on.
    struct Pool;

    /// The object a verb acts on, and whether the verb also destroys it.
    struct Operands {
        object: ObjectRef,
        lost: bool,
    }

    impl Create for Pool {
        type Operands = Operands;

        fn container(_operands: &Operands) -> Option<DprcId> {
            None
        }

        fn create<M: McControl + WireRead + WireControl, K: KernelControl>(
            run: &Run<M, K>,
            operands: &Operands,
        ) -> Result<(ObjectRef, Settled), ActError> {
            ISSUED.with(|issued| issued.set(issued.get() + 1));
            let acting = Acting::new(run.mc());
            let created = acting.dpbp_create(None, &ConstructName::from("spare"))?;
            if operands.lost {
                acting.pool_destroy(&created)?;
            }
            let settled = Accepted::<()>::new(ActVerb::Create, created).left_to_the_verdict();
            Ok((created, settled))
        }
    }

    impl Destroy for Pool {
        type Operands = Operands;

        fn object(operands: &Operands) -> ObjectRef {
            operands.object
        }

        fn destroy<M: McControl + WireRead + WireControl, K: KernelControl>(
            run: &Run<M, K>,
            operands: &Operands,
        ) -> Result<Settled, ActError> {
            ISSUED.with(|issued| issued.set(issued.get() + 1));
            if operands.lost {
                Acting::new(run.mc()).pool_destroy(&operands.object)?;
            }
            Ok(Accepted::<()>::new(ActVerb::Destroy, operands.object).left_to_the_verdict())
        }
    }

    impl Config for Pool {
        type Operands = Operands;

        fn object(operands: &Operands) -> ObjectRef {
            operands.object
        }

        fn config<M: McControl + WireRead + WireControl, K: KernelControl>(
            run: &Run<M, K>,
            operands: &Operands,
        ) -> Result<Settled, ActError> {
            ISSUED.with(|issued| issued.set(issued.get() + 1));
            let acting = Acting::new(run.mc());
            acting.dprc_assign(FakeBackend::DEFAULT_ROOT, operands.object, None, Some(true))?;
            if operands.lost {
                acting.pool_destroy(&operands.object)?;
            }
            Ok(Accepted::<()>::new(ActVerb::Config, operands.object).not_readable())
        }
    }

    const HELD: u32 = 3;

    /// The fake board: dpbp.3 in the root container.
    fn board() -> FakeBackend {
        FakeBackend::new().with_pool_object(
            FakeBackend::DEFAULT_ROOT,
            ObservedPoolObject {
                object: ObjectRef::new(Family::Dpbp, HELD),
                label: RawLabel::from(""),
                plugged: true,
                drawn: false,
            },
        )
    }

    fn operands(ordinal: u32, lost: bool) -> Operands {
        ISSUED.with(|issued| issued.set(0));
        Operands {
            object: ObjectRef::new(Family::Dpbp, ordinal),
            lost,
        }
    }

    #[test]
    fn a_create_whose_new_object_is_not_listed_is_contradicted() {
        let fake = board();
        // The read before reads a listed object; the read after reads the created one.
        let reader = || Listing::new(&fake, None, ObjectRef::new(Family::Dpbp, HELD));
        let kept = create::<Pool, _, _, _>(
            reader(),
            &Run::new(&fake, &fake, FakeBackend::DEFAULT_ROOT),
            &operands(HELD, false),
        );
        assert!(matches!(
            kept,
            Ok(Verdict::Done {
                after: Reading::Held(())
            })
        ));
        let lost = create::<Pool, _, _, _>(
            reader(),
            &Run::new(&fake, &fake, FakeBackend::DEFAULT_ROOT),
            &operands(HELD, true),
        );
        assert!(matches!(
            lost,
            Ok(Verdict::Contradicted {
                after: Reading::Missing
            })
        ));
    }

    #[test]
    fn a_destroy_that_still_lists_the_object_is_contradicted() {
        let fake = board();
        let object = ObjectRef::new(Family::Dpbp, HELD);
        let kept = destroy::<Pool, _, _, _>(
            Listing::new(&fake, None, object),
            &Run::new(&fake, &fake, FakeBackend::DEFAULT_ROOT),
            &operands(HELD, false),
        );
        assert!(matches!(
            kept,
            Ok(Verdict::Contradicted {
                after: Reading::Held(())
            })
        ));
        let gone = destroy::<Pool, _, _, _>(
            Listing::new(&fake, None, object),
            &Run::new(&fake, &fake, FakeBackend::DEFAULT_ROOT),
            &operands(HELD, true),
        );
        assert!(matches!(
            gone,
            Ok(Verdict::Done {
                after: Reading::Missing
            })
        ));
    }

    #[test]
    fn a_config_is_never_contradicted() {
        let object = ObjectRef::new(Family::Dpbp, HELD);
        for lost in [false, true] {
            let fake = board();
            let verdict = config::<Pool, _, _, _>(
                Listing::new(&fake, None, object),
                &Run::new(&fake, &fake, FakeBackend::DEFAULT_ROOT),
                &operands(HELD, lost),
            );
            assert!(matches!(verdict, Ok(Verdict::Done { .. })), "{lost}");
        }
    }

    #[test]
    fn an_entry_on_an_absent_object_sends_nothing() {
        let fake = board();
        let absent = ObjectRef::new(Family::Dpbp, HELD + 1);
        let verdict = config::<Pool, _, _, _>(
            Listing::new(&fake, None, absent),
            &Run::new(&fake, &fake, FakeBackend::DEFAULT_ROOT),
            &operands(HELD + 1, true),
        );
        assert!(matches!(verdict, Ok(Verdict::Absent)));
        assert_eq!(ISSUED.with(Cell::get), 0);
    }
}
