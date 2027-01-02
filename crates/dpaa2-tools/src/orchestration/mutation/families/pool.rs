//! The pool families' object verbs: create, destroy and config of the buffer pool, the I/O
//! portal, the concentrator and the command portal (object-mutations design D1).
//!
//! A pool object has no endpoint, so its create rides the wire seam, labels the object and
//! plugs it unless told not to (ADR-0030); its destroy is the pool destroy act. A create and a
//! destroy are left to the verdict; a config stamps the label, the only attribute a pool
//! object's config sets, and checks it on the object's listing row
//! (object-mutations design D5).

use dpaa2_api::contract::{Acting, CreateShape};
use dpaa2_api::families::dpio::{DpioCfg, Priorities};

use crate::orchestration::mutation::lifecycle::lifecycle;

lifecycle! {
    /// The buffer pool family, `dpbp`.
    BufferPools: leaf Dpbp(()) => shape |_configuration| CreateShape::Dpbp,
        destroy |run, object| Acting::new(run.mc()).pool_destroy(object);
    /// The I/O portal family, `dpio`.
    IoPortals: leaf Dpio(DpioCfg) => shape |configuration| CreateShape::Dpio(*configuration),
        destroy |run, object| Acting::new(run.mc()).pool_destroy(object);
    /// The concentrator family, `dpcon`.
    Concentrators: leaf Dpcon(Priorities) => shape |priorities| CreateShape::Dpcon(*priorities),
        destroy |run, object| Acting::new(run.mc()).pool_destroy(object);
    /// The command portal family, `dpmcp`.
    CommandPortals: leaf Dpmcp(()) => shape |_configuration| CreateShape::Dpmcp,
        destroy |run, object| Acting::new(run.mc()).pool_destroy(object);
}

#[cfg(test)]
mod tests {
    use dpaa2_api::contract::fake::FakeBackend;
    use dpaa2_api::contract::{ActError, ActObject, ActVerb, McControl};
    use dpaa2_api::core::error::Error;
    use dpaa2_api::core::family::Family;
    use dpaa2_api::core::model::{DprcId, ObjectRef};
    use dpaa2_api::core::types::ConstructName;
    use dpaa2_api::families::dpio::default_dpio_cfg;
    use dpaa2_api::families::pool_lifecycle::ObservedPoolObject;
    use dpaa2_api::families::pool_lifecycle::dpcon_default_priorities;

    use super::*;

    use crate::orchestration::mutation::lifecycle::tests::{
        CHILD, RUN_ROOT, WireRow, a_plug_the_driver_cannot_take_is_refused, act_of, board,
        board_on, created_on, failed, seeded, wire_row_tests,
    };
    use crate::orchestration::mutation::{
        Config, Create, LabelOperands, LeafCreateOperands, Settled,
    };
    use crate::orchestration::run::Run;

    impl WireRow for BufferPools {
        const FAMILY: Family = Family::Dpbp;

        fn operands(
            container: Option<DprcId>,
            label: ConstructName,
            plug: bool,
        ) -> LeafCreateOperands<()> {
            LeafCreateOperands {
                container,
                label,
                configuration: (),
                plug,
            }
        }
    }

    impl WireRow for IoPortals {
        const FAMILY: Family = Family::Dpio;

        fn operands(
            container: Option<DprcId>,
            label: ConstructName,
            plug: bool,
        ) -> LeafCreateOperands<DpioCfg> {
            LeafCreateOperands {
                container,
                label,
                configuration: default_dpio_cfg(),
                plug,
            }
        }
    }

    impl WireRow for Concentrators {
        const FAMILY: Family = Family::Dpcon;

        fn operands(
            container: Option<DprcId>,
            label: ConstructName,
            plug: bool,
        ) -> LeafCreateOperands<Priorities> {
            LeafCreateOperands {
                container,
                label,
                configuration: dpcon_default_priorities(),
                plug,
            }
        }
    }

    impl WireRow for CommandPortals {
        const FAMILY: Family = Family::Dpmcp;

        fn operands(
            container: Option<DprcId>,
            label: ConstructName,
            plug: bool,
        ) -> LeafCreateOperands<()> {
            LeafCreateOperands {
                container,
                label,
                configuration: (),
                plug,
            }
        }
    }

    mod buffer_pools {
        use super::*;

        wire_row_tests!(BufferPools);
    }

    mod io_portals {
        use super::*;

        wire_row_tests!(IoPortals);
    }

    mod concentrators {
        use super::*;

        wire_row_tests!(Concentrators);
    }

    mod command_portals {
        use super::*;

        wire_row_tests!(CommandPortals);
    }

    fn label() -> ConstructName {
        ConstructName::from("pool0")
    }

    /// One object of each pool family, created through its verb in `container`.
    fn each(fake: &FakeBackend, container: Option<DprcId>) -> [ObjectRef; 4] {
        each_on(fake, FakeBackend::DEFAULT_ROOT, container)
    }

    /// [`each`] on a board opened at `root`.
    fn each_on(fake: &FakeBackend, root: DprcId, container: Option<DprcId>) -> [ObjectRef; 4] {
        [
            created_on::<BufferPools>(fake, root, &BufferPools::operands(container, label(), true)),
            created_on::<IoPortals>(fake, root, &IoPortals::operands(container, label(), true)),
            created_on::<Concentrators>(
                fake,
                root,
                &Concentrators::operands(container, label(), true),
            ),
            created_on::<CommandPortals>(
                fake,
                root,
                &CommandPortals::operands(container, label(), true),
            ),
        ]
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

    fn assert_listed(fake: &FakeBackend, container: Option<DprcId>, object: ObjectRef) {
        let listed = row(fake, container, object).expect("the container lists the object");
        assert!(listed.plugged);
        assert_eq!(listed.label.as_str(), "pool0");
    }

    /// Runs the config of `object`'s family with `label`.
    fn configured(
        fake: &FakeBackend,
        object: ObjectRef,
        label: ConstructName,
    ) -> Result<Settled, ActError> {
        configured_on(fake, FakeBackend::DEFAULT_ROOT, object, label)
    }

    /// [`configured`] on a board opened at `root`.
    fn configured_on(
        fake: &FakeBackend,
        root: DprcId,
        object: ObjectRef,
        label: ConstructName,
    ) -> Result<Settled, ActError> {
        let operands = LabelOperands { object, label };
        let run = Run::new(fake, fake, root);
        match object.family() {
            Family::Dpbp => BufferPools::config(&run, &operands),
            Family::Dpio => IoPortals::config(&run, &operands),
            Family::Dpcon => Concentrators::config(&run, &operands),
            _ => CommandPortals::config(&run, &operands),
        }
    }

    #[test]
    fn a_create_in_a_child_lists_the_object_held_there_only() {
        let fake = board();
        for object in each(&fake, Some(CHILD)) {
            assert_listed(&fake, Some(CHILD), object);
            assert_eq!(row(&fake, None, object), None);
        }
    }

    #[test]
    fn a_create_naming_the_root_container_is_the_root_create() {
        let fake = FakeBackend::new();
        let operands = BufferPools::operands(Some(FakeBackend::DEFAULT_ROOT), label(), true);
        assert_eq!(
            BufferPools::container(&operands),
            Some(FakeBackend::DEFAULT_ROOT)
        );
        for object in each(&fake, Some(FakeBackend::DEFAULT_ROOT)) {
            assert_listed(&fake, None, object);
        }
    }

    #[test]
    fn a_wire_label_set_that_does_not_take_fails_the_config() {
        let fake = FakeBackend::new();
        let [object, ..] = each(&fake, None);
        let fake = fake.with_wire_label_set_that_does_not_take();
        let error = failed(configured(&fake, object, ConstructName::from("pool1")));
        assert_eq!(act_of(&error).verb, ActVerb::Config);
        assert_eq!(act_of(&error).object, ActObject::Existing(object));
        assert!(matches!(
            &error.cause,
            Error::LabelNotTaken { asked, read, .. } if asked.as_str() == "pool1" && read.as_str() == "pool0"
        ));
    }

    // The holder read fails before any act, so the cause is the read's, not the backend's.
    #[test]
    fn a_config_of_an_object_no_container_holds_sends_nothing() {
        let fake = board();
        let absent = ObjectRef::new(Family::Dpbp, 9);
        let error = failed(configured(&fake, absent, ConstructName::from("pool1")));
        assert_eq!(act_of(&error).verb, ActVerb::Config);
        assert_eq!(act_of(&error).object, ActObject::Existing(absent));
        assert!(
            matches!(&error.cause, Error::Backend(detail) if detail.starts_with("no container holds"))
        );
    }

    #[test]
    fn a_create_on_another_root_lands_in_that_root_or_its_child() {
        for container in [None, Some(RUN_ROOT)] {
            let (fake, _) = board_on(RUN_ROOT);
            for object in each_on(&fake, RUN_ROOT, container) {
                assert_listed(&fake, Some(RUN_ROOT), object);
            }
        }
        let (fake, child) = board_on(RUN_ROOT);
        for object in each_on(&fake, RUN_ROOT, Some(child)) {
            assert_listed(&fake, Some(child), object);
            assert_eq!(row(&fake, Some(RUN_ROOT), object), None);
        }
    }

    #[test]
    fn a_label_config_on_another_root_relabels_the_row_in_that_root() {
        let (fake, _) = board_on(RUN_ROOT);
        let [object, ..] = each_on(&fake, RUN_ROOT, None);
        configured_on(&fake, RUN_ROOT, object, ConstructName::from("pool1")).expect("the config");
        let listed = row(&fake, Some(RUN_ROOT), object).expect("the root lists the object");
        assert_eq!(listed.label.as_str(), "pool1");
    }

    // object-mutations task 3.10: every per-CPU portal seat is taken at boot.
    #[test]
    fn a_portal_plug_beside_a_driver_held_portal_is_refused_and_an_unplugged_create_is_done() {
        let served = ObjectRef::new(Family::Dpio, 0);
        let fake = seeded(FakeBackend::new(), FakeBackend::DEFAULT_ROOT, served, true);
        a_plug_the_driver_cannot_take_is_refused::<IoPortals>(&fake, None, served);
        IoPortals::create(
            &Run::new(&fake, &fake, FakeBackend::DEFAULT_ROOT),
            &IoPortals::operands(None, label(), false),
        )
        .expect("the create");
    }
}
