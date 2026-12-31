//! The crypto interface family's object verbs: create, destroy and config of the `dpseci`
//! (object-mutations design D1).
//!
//! A create and a destroy are left to the verdict; a config stamps the label, the only
//! attribute that changes after create, and checks it on the listing row
//! (object-mutations design D5).

use dpaa2_api::contract::{ActVerb, Acting};
use dpaa2_api::core::error::Error;
use dpaa2_api::families::dpseci::{DpseciCfg, Refusal};

use crate::orchestration::mutation::command::{child, held_for};
use crate::orchestration::mutation::lifecycle::lifecycle;

lifecycle! {
    /// The crypto interface family, `dpseci`.
    CryptoInterfaces: DpseciCfg =>
        create |acting, container, operands|
            acting.create_dpseci_in(container, &operands.configuration, &operands.label),
        destroy |mc, object| {
            let (holder, _) = held_for(ActVerb::Destroy, mc, *object)?;
            Acting::new(mc).destroy_dpseci(child(Some(holder)), object)
        };
}

/// `ranged!(Name: Type, low, high, refusal)` mints a number of one create field that takes only
/// the library's range `low..=high`, refused with the library's own `refusal`.
macro_rules! ranged {
    ($(#[$attribute:meta])* $name:ident: $type:ty, $low:expr, $high:expr, $refusal:expr;) => {
        $(#[$attribute])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub struct $name($type);

        impl $name {
            /// The highest number the library takes; the bound tests pin that it fits.
            #[allow(clippy::cast_possible_truncation, reason = "a library bound fits a create number")]
            pub const HI: u16 = $high as u16;

            /// The number `number` names.
            ///
            /// # Errors
            /// Refuses a number outside the library's range.
            pub fn new(number: u16) -> Result<Self, Error> {
                <$type>::try_from(number)
                    .ok()
                    .filter(|value| ($low..=$high).contains(value))
                    .map(Self)
                    .ok_or_else(|| $refusal.into())
            }

            /// The number in the library's type.
            #[must_use]
            pub const fn get(self) -> $type {
                self.0
            }
        }
    };
}

ranged! {
    /// The queue count of a crypto interface create.
    QueueCount: usize, 1, DpseciCfg::MAX_QUEUE_NUM, Refusal::QueueCountOutOfRange;
}

ranged! {
    /// The priority of one queue of a crypto interface create.
    Priority: u8, DpseciCfg::MIN_PRIORITY, DpseciCfg::MAX_PRIORITY, Refusal::PriorityOutOfRange;
}

#[cfg(test)]
mod tests {
    use dpaa2_api::contract::fake::FakeBackend;
    use dpaa2_api::contract::{ActObject, AttemptedAct};
    use dpaa2_api::core::error::Error;
    use dpaa2_api::core::family::Family;
    use dpaa2_api::families::dprc;
    use dpaa2_api::families::dpseci::{DpseciOpt, OptionMask};
    use dpaa2_api::families::pool_lifecycle::ObservedPoolObject;

    use dpaa2_api::contract::{ActError, McControl};
    use dpaa2_api::core::model::{DprcId, ObjectRef};
    use dpaa2_api::core::types::ConstructName;

    use super::*;
    use crate::orchestration::mutation::{
        Config, ContainerListing, Create, CreateOperands, Destroy, DestroyOperands, LabelOperands,
        Listing, Reading, Settled, Verdict, create, destroy, holding,
    };

    const CHILD: DprcId = DprcId::new(2);

    /// A fake board with one child container, `dprc.2`, made by the fake's own create.
    fn board() -> FakeBackend {
        let fake = FakeBackend::new();
        let child = fake
            .dprc_create(
                DprcId::ROOT,
                dprc::Options::DEFAULT,
                &ConstructName::from("neta"),
            )
            .expect("the child is created");
        assert_eq!(child, CHILD);
        fake
    }

    /// Creates one crypto interface labelled `sec0` through the verb in `container`.
    fn created(fake: &FakeBackend, container: Option<DprcId>) -> ObjectRef {
        let operands = CreateOperands {
            container,
            label: ConstructName::from("sec0"),
            configuration: DpseciCfg::new(
                OptionMask::empty().with_flag(DpseciOpt::HasCg),
                2,
                vec![2, 4],
            )
            .expect("a valid create block"),
        };
        let listing =
            ContainerListing::new(fake, CryptoInterfaces::container(&operands), Family::Dpseci);
        let verdict = create::<CryptoInterfaces, _, _, _>(listing, fake, fake, &operands);
        let Ok(Verdict::Done {
            after: Reading::Held(listed),
        }) = verdict
        else {
            panic!("expected done, got {verdict:?}");
        };
        let [object] = listed[..] else {
            panic!("expected one listed object, got {listed:?}");
        };
        object
    }

    /// The row `container`, the root when `None`, lists for `object`.
    fn row(
        fake: &FakeBackend,
        container: Option<DprcId>,
        object: ObjectRef,
    ) -> Option<ObservedPoolObject> {
        fake.observe_objects(container)
            .expect("the listing")
            .into_iter()
            .find(|row| row.object == object)
    }

    fn configured(
        fake: &FakeBackend,
        object: ObjectRef,
        label: ConstructName,
    ) -> Result<Settled, ActError> {
        CryptoInterfaces::config(fake, fake, &LabelOperands { object, label })
    }

    fn failed(result: Result<Settled, ActError>) -> ActError {
        match result {
            Ok(_) => panic!("expected a failure"),
            Err(error) => error,
        }
    }

    fn act_of(error: &ActError) -> &AttemptedAct {
        error.act.as_ref().expect("a failed verb names its act")
    }

    fn refused<T: std::fmt::Debug>(number: Result<T, Error>) -> Refusal {
        match number {
            Err(Error::DpseciRefusal(refusal)) => refusal,
            other => panic!("expected a refusal, got {other:?}"),
        }
    }

    #[test]
    fn the_lowest_queue_count_is_one() {
        assert_eq!(QueueCount::new(1).map(QueueCount::get).ok(), Some(1));
        assert_eq!(refused(QueueCount::new(0)), Refusal::QueueCountOutOfRange);
    }

    #[test]
    fn the_highest_queue_count_is_the_library_ceiling() {
        assert_eq!(usize::from(QueueCount::HI), DpseciCfg::MAX_QUEUE_NUM);
        let count = QueueCount::new(QueueCount::HI).map(QueueCount::get).ok();
        assert_eq!(count, Some(DpseciCfg::MAX_QUEUE_NUM));
        let refusal = refused(QueueCount::new(QueueCount::HI + 1));
        assert_eq!(refusal, Refusal::QueueCountOutOfRange);
    }

    #[test]
    fn the_lowest_priority_is_the_library_floor() {
        let lowest = u16::from(DpseciCfg::MIN_PRIORITY);
        let priority = Priority::new(lowest).map(Priority::get).ok();
        assert_eq!(priority, Some(DpseciCfg::MIN_PRIORITY));
        assert_eq!(
            refused(Priority::new(lowest - 1)),
            Refusal::PriorityOutOfRange
        );
    }

    #[test]
    fn the_highest_priority_is_the_library_ceiling() {
        assert_eq!(Priority::HI, u16::from(DpseciCfg::MAX_PRIORITY));
        let priority = Priority::new(Priority::HI).map(Priority::get).ok();
        assert_eq!(priority, Some(DpseciCfg::MAX_PRIORITY));
        assert_eq!(
            refused(Priority::new(Priority::HI + 1)),
            Refusal::PriorityOutOfRange
        );
    }

    #[test]
    fn a_create_in_the_root_lists_one_crypto_interface_there() {
        let fake = FakeBackend::new();
        let object = created(&fake, None);
        assert_eq!(object.family(), Family::Dpseci);
        let listed = row(&fake, None, object).expect("the root lists the interface");
        assert_eq!(listed.label.as_str(), "sec0");
    }

    #[test]
    fn a_create_in_a_child_lists_the_crypto_interface_in_the_child_only() {
        let fake = board();
        let object = created(&fake, Some(CHILD));
        assert!(row(&fake, Some(CHILD), object).is_some());
        assert_eq!(row(&fake, None, object), None);
    }

    #[test]
    fn a_destroy_unlists_the_crypto_interface() {
        let fake = board();
        for container in [None, Some(CHILD)] {
            let object = created(&fake, container);
            let verdict = destroy::<CryptoInterfaces, _, _, _>(
                Listing::new(&fake, container, object),
                &fake,
                &fake,
                &DestroyOperands { object },
            );
            assert!(matches!(
                verdict,
                Ok(Verdict::Done {
                    after: Reading::Missing
                })
            ));
            assert_eq!(holding(&fake, object).expect("the listings"), None);
        }
    }

    // The holder read fails before any act, so the backend sees no destroy.
    #[test]
    fn a_destroy_of_a_crypto_interface_no_container_holds_sends_nothing() {
        let fake = board();
        let absent = ObjectRef::new(Family::Dpseci, 9);
        let error = failed(CryptoInterfaces::destroy(
            &fake,
            &fake,
            &DestroyOperands { object: absent },
        ));
        assert_eq!(act_of(&error).verb, ActVerb::Destroy);
        assert_eq!(act_of(&error).object, ActObject::Existing(absent));
        assert!(
            matches!(&error.cause, Error::Backend(detail) if detail.starts_with("no container holds"))
        );
        assert!(
            !fake
                .audit()
                .iter()
                .any(|entry| entry.starts_with("destroy:"))
        );
    }

    #[test]
    fn a_config_sets_the_label_the_listing_row_shows() {
        let fake = board();
        let object = created(&fake, Some(CHILD));
        configured(&fake, object, ConstructName::from("sec1")).expect("the config");
        let listed = row(&fake, Some(CHILD), object).expect("the child lists the interface");
        assert_eq!(listed.label.as_str(), "sec1");
    }

    #[test]
    fn a_wire_label_set_that_does_not_take_fails_the_config() {
        let fake = FakeBackend::new().with_wire_label_set_that_does_not_take();
        let object = created(&fake, None);
        let error = failed(configured(&fake, object, ConstructName::from("sec1")));
        assert_eq!(act_of(&error).verb, ActVerb::Config);
        assert_eq!(act_of(&error).object, ActObject::Existing(object));
        assert!(matches!(
            &error.cause,
            Error::LabelNotTaken { asked, read, .. } if asked.as_str() == "sec1" && read.as_str() == "sec0"
        ));
    }
}
