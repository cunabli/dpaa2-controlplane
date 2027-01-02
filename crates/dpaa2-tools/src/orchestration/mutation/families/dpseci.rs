//! The crypto interface family's object verbs: create, destroy and config of the `dpseci`
//! (object-mutations design D1).
//!
//! A dpseci has no endpoint, so its create rides the wire seam, labels the object and plugs it
//! unless told not to (ADR-0030); its destroy is the family's own act. A create and a destroy
//! are left to the verdict; a config stamps the label, the only attribute that changes after
//! create, and checks it on the listing row (object-mutations design D5).

use dpaa2_api::contract::{ActVerb, Acting, CreateShape};
use dpaa2_api::families::dpseci::{DpseciCfg, Refusal};

use crate::orchestration::mutation::command::{child, held_for, ranged};
use crate::orchestration::mutation::lifecycle::lifecycle;

lifecycle! {
    /// The crypto interface family, `dpseci`.
    CryptoInterfaces: leaf Dpseci(DpseciCfg) =>
        shape |configuration| CreateShape::Dpseci(configuration.clone()),
        destroy |run, object| {
            let (holder, _) = held_for(ActVerb::Destroy, run, *object)?;
            Acting::new(run.mc()).destroy_dpseci(child(run, Some(holder)), object)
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
    use dpaa2_api::contract::{ActObject, McControl};
    use dpaa2_api::core::error::Error;
    use dpaa2_api::core::family::Family;
    use dpaa2_api::core::model::{DprcId, ObjectRef};
    use dpaa2_api::core::types::ConstructName;
    use dpaa2_api::families::dprc::{FSL_MC_DPRC_DRIVER, VFIO_FSL_MC_DRIVER};
    use dpaa2_api::families::dpseci::{DpseciOpt, OptionMask};
    use dpaa2_api::families::pool_lifecycle::{ObservedPoolObject, RawDriver};

    use super::*;

    use crate::orchestration::mutation::lifecycle::tests::{
        CHILD, RUN_ROOT, WireRow, a_plug_the_driver_cannot_take_is_refused,
        a_plug_the_driver_cannot_take_is_refused_on, act_of, board, board_on, created, failed,
        label, operands, seeded, wire_row_tests,
    };
    use crate::orchestration::mutation::{
        Config, Create, Destroy, DestroyOperands, LabelOperands, LeafCreateOperands, Listing,
        Reading, Verdict, destroy, holding,
    };
    use crate::orchestration::run::Run;

    impl WireRow for CryptoInterfaces {
        const FAMILY: Family = Family::Dpseci;

        fn operands(
            container: Option<DprcId>,
            label: ConstructName,
            plug: bool,
        ) -> LeafCreateOperands<DpseciCfg> {
            LeafCreateOperands {
                container,
                label,
                configuration: DpseciCfg::new(
                    OptionMask::empty().with_flag(DpseciOpt::HasCg),
                    2,
                    vec![2, 4],
                )
                .expect("a valid create block"),
                plug,
            }
        }
    }

    wire_row_tests!(CryptoInterfaces);

    /// Creates one crypto interface through the verb in `container`.
    fn interface(fake: &FakeBackend, container: Option<DprcId>) -> ObjectRef {
        created::<CryptoInterfaces>(fake, &operands::<CryptoInterfaces>(container, true))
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
    fn a_create_in_a_child_lists_the_crypto_interface_in_the_child_only() {
        let fake = board();
        let object = interface(&fake, Some(CHILD));
        assert!(row(&fake, Some(CHILD), object).is_some());
        assert_eq!(row(&fake, None, object), None);
    }

    #[test]
    fn a_created_crypto_interface_reads_back_its_queues_and_priorities() {
        let fake = FakeBackend::new();
        let object = interface(&fake, None);
        let detail = fake
            .observe_dpseci(FakeBackend::DEFAULT_ROOT, object)
            .expect("the detail");
        assert_eq!(detail.num_tx_queues, Some(2));
        assert_eq!(detail.num_rx_queues, Some(2));
        assert_eq!(detail.tx_priorities, vec![2, 4]);
    }

    #[test]
    fn a_destroy_unlists_the_crypto_interface() {
        let fake = board();
        for container in [None, Some(CHILD)] {
            let object = interface(&fake, container);
            let verdict = destroy::<CryptoInterfaces, _, _, _>(
                Listing::new(&fake, container, object),
                &Run::new(&fake, &fake, FakeBackend::DEFAULT_ROOT),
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
            &Run::new(&fake, &fake, FakeBackend::DEFAULT_ROOT),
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
    fn a_wire_label_set_that_does_not_take_fails_the_config() {
        let fake = FakeBackend::new();
        let object = interface(&fake, None);
        let fake = fake.with_wire_label_set_that_does_not_take();
        let error = failed(CryptoInterfaces::config(
            &Run::new(&fake, &fake, FakeBackend::DEFAULT_ROOT),
            &LabelOperands {
                object,
                label: ConstructName::from("sec1"),
            },
        ));
        assert_eq!(act_of(&error).verb, ActVerb::Config);
        assert_eq!(act_of(&error).object, ActObject::Existing(object));
        assert!(matches!(
            &error.cause,
            Error::LabelNotTaken { asked, read, .. }
                if asked.as_str() == "sec1" && read.as_str() == label::<CryptoInterfaces>().as_str()
        ));
    }

    // object-mutations task 3.10: the crypto driver claims its names for the boot.
    const SERVED: ObjectRef = ObjectRef::new(Family::Dpseci, 0);

    /// A board with one child whose root lists `SERVED`, held by a driver when `bound`.
    fn served(bound: bool) -> FakeBackend {
        seeded(board(), FakeBackend::DEFAULT_ROOT, SERVED, bound)
    }

    #[test]
    fn a_plug_in_the_root_beside_a_driver_held_crypto_interface_is_refused() {
        a_plug_the_driver_cannot_take_is_refused::<CryptoInterfaces>(&served(true), None, SERVED);
    }

    #[test]
    fn a_create_not_asked_to_plug_beside_a_driver_held_crypto_interface_is_done() {
        let fake = served(true);
        CryptoInterfaces::create(
            &Run::new(&fake, &fake, FakeBackend::DEFAULT_ROOT),
            &operands::<CryptoInterfaces>(None, false),
        )
        .expect("the create");
    }

    #[test]
    fn a_plug_in_a_child_no_driver_holds_is_done() {
        let fake = served(true);
        created::<CryptoInterfaces>(&fake, &operands::<CryptoInterfaces>(Some(CHILD), true));
    }

    #[test]
    fn a_plug_in_a_child_the_kernel_serves_is_refused() {
        let fake = served(true).with_bound_dprc(CHILD, RawDriver::from(FSL_MC_DPRC_DRIVER));
        a_plug_the_driver_cannot_take_is_refused::<CryptoInterfaces>(&fake, Some(CHILD), SERVED);
    }

    #[test]
    fn a_plug_beside_a_crypto_interface_no_driver_holds_is_done() {
        let fake = served(false);
        CryptoInterfaces::create(
            &Run::new(&fake, &fake, FakeBackend::DEFAULT_ROOT),
            &operands::<CryptoInterfaces>(None, true),
        )
        .expect("the create");
    }

    #[test]
    fn a_plug_on_another_root_beside_a_driver_held_crypto_interface_is_refused() {
        let (fake, _) = board_on(RUN_ROOT);
        let fake = seeded(fake, RUN_ROOT, SERVED, true);
        a_plug_the_driver_cannot_take_is_refused_on::<CryptoInterfaces>(
            &fake, RUN_ROOT, None, SERVED,
        );
    }

    #[test]
    fn a_plug_in_the_root_beside_a_driver_held_crypto_interface_in_a_served_child_is_refused() {
        let fake = seeded(board(), CHILD, SERVED, true)
            .with_bound_dprc(CHILD, RawDriver::from(FSL_MC_DPRC_DRIVER));
        a_plug_the_driver_cannot_take_is_refused::<CryptoInterfaces>(&fake, None, SERVED);
    }

    #[test]
    fn a_plug_beside_a_crypto_interface_handed_to_vfio_is_done() {
        let fake = served(false).with_bound_object(SERVED, RawDriver::from(VFIO_FSL_MC_DRIVER));
        CryptoInterfaces::create(
            &Run::new(&fake, &fake, FakeBackend::DEFAULT_ROOT),
            &operands::<CryptoInterfaces>(None, true),
        )
        .expect("the create");
    }
}
