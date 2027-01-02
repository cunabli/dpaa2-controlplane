//! The clock family's object verbs: create, destroy, config and unbind of the `dprtc`
//! (object-mutations design D1; object-mutations design D3).
//!
//! The wire seam alone carries its create and destroy. A dprtc has no endpoint, so its create
//! labels and plugs it unless told not to (ADR-0030). The board holds one clock, which the
//! kernel's driver takes at boot, so a destroy needs its unbind first.

use dpaa2_api::contract::CreateShape;

use crate::orchestration::mutation::lifecycle::lifecycle;

lifecycle! {
    /// The clock family, `dprtc`.
    Clocks: leaf Dprtc(()) => shape |_configuration| CreateShape::Dprtc, unbind;
}

#[cfg(test)]
mod tests {
    use dpaa2_api::contract::fake::FakeBackend;
    use dpaa2_api::contract::{ActObject, ActVerb, KernelControl, McControl};
    use dpaa2_api::core::error::Error;
    use dpaa2_api::core::family::Family;
    use dpaa2_api::core::model::DprcId;
    use dpaa2_api::core::types::ConstructName;
    use dpaa2_api::families::pool_lifecycle::RawDriver;

    use super::*;

    use crate::orchestration::mutation::lifecycle::tests::{
        CHILD, WireRow, act_of, board, created, failed, label, operands, wire_row_tests,
    };
    use crate::orchestration::mutation::{Create, LeafCreateOperands, Unbind, UnbindOperands};
    use crate::orchestration::run::Run;

    impl WireRow for Clocks {
        const FAMILY: Family = Family::Dprtc;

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

    wire_row_tests!(Clocks);

    #[test]
    fn a_second_clock_is_refused_before_any_act() {
        let fake = FakeBackend::new();
        let first = created::<Clocks>(&fake, &operands::<Clocks>(None, true));
        let listed = fake.observe_objects(None).expect("listing");
        let error = failed(Clocks::create(
            &Run::new(&fake, &fake, FakeBackend::DEFAULT_ROOT),
            &operands::<Clocks>(None, true),
        ));
        assert_eq!(act_of(&error).verb, ActVerb::Create);
        assert_eq!(
            act_of(&error).object,
            ActObject::New {
                family: Family::Dprtc,
                label: label::<Clocks>(),
            }
        );
        // A create sent to the fake would answer its no-space status instead.
        assert!(matches!(error.cause, Error::SingleObjectExists { object } if object == first));
        assert_eq!(fake.observe_objects(None).expect("listing"), listed);
    }

    #[test]
    fn a_clock_held_in_a_child_refuses_a_root_create() {
        let fake = board();
        let first = created::<Clocks>(&fake, &operands::<Clocks>(Some(CHILD), true));
        let error = failed(Clocks::create(
            &Run::new(&fake, &fake, FakeBackend::DEFAULT_ROOT),
            &operands::<Clocks>(None, true),
        ));
        assert!(matches!(error.cause, Error::SingleObjectExists { object } if object == first));
        let root = fake.observe_objects(None).expect("listing");
        assert!(!root.iter().any(|row| row.object.family() == Family::Dprtc));
    }

    fn driver() -> RawDriver {
        RawDriver::from("ptp_dpaa2")
    }

    #[test]
    fn an_unbind_releases_the_bound_clock() {
        let fake = FakeBackend::new();
        let object = created::<Clocks>(&fake, &operands::<Clocks>(None, true));
        let fake = fake.with_bound_object(object, driver());
        Clocks::unbind(
            &Run::new(&fake, &fake, FakeBackend::DEFAULT_ROOT),
            &UnbindOperands { object },
        )
        .expect("the unbind");
        assert_eq!(fake.driver_of(&object).expect("the driver"), None);
    }

    #[test]
    fn an_unbind_that_leaves_the_driver_fails_still_bound() {
        let fake = FakeBackend::new().with_object_unbind_that_leaves_the_driver();
        let object = created::<Clocks>(&fake, &operands::<Clocks>(None, true));
        let fake = fake.with_bound_object(object, driver());
        let error = failed(Clocks::unbind(
            &Run::new(&fake, &fake, FakeBackend::DEFAULT_ROOT),
            &UnbindOperands { object },
        ));
        assert_eq!(act_of(&error).verb, ActVerb::Unbind);
        assert!(matches!(error.cause, Error::StillBound { object: bound, .. } if bound == object));
    }
}
