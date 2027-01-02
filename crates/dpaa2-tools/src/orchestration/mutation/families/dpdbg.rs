//! The debug object family's object verbs: create, destroy and config of the `dpdbg`
//! (object-mutations design D1).
//!
//! The wire seam alone carries its create and destroy. A dpdbg has no endpoint, so its create
//! labels and plugs it unless told not to (ADR-0030). The board holds one, in the root
//! container only (docs/baseline/dpdbg.md DPDBG-I1).

use dpaa2_api::contract::CreateShape;

use crate::orchestration::mutation::lifecycle::lifecycle;

lifecycle! {
    /// The debug object family, `dpdbg`.
    DebugObjects: leaf Dpdbg(()) => shape |_configuration| CreateShape::Dpdbg;
}

#[cfg(test)]
mod tests {
    use dpaa2_api::contract::fake::FakeBackend;
    use dpaa2_api::contract::{ActObject, ActVerb, McControl};
    use dpaa2_api::core::error::Error;
    use dpaa2_api::core::family::Family;
    use dpaa2_api::core::model::DprcId;
    use dpaa2_api::core::types::ConstructName;

    use super::*;

    use crate::orchestration::mutation::lifecycle::tests::{
        CHILD, RUN_ROOT, WireRow, act_of, board, board_on, created, created_on, failed, label,
        operands, row, wire_row_tests,
    };
    use crate::orchestration::mutation::{Create, LeafCreateOperands};
    use crate::orchestration::run::Run;

    impl WireRow for DebugObjects {
        const FAMILY: Family = Family::Dpdbg;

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

    wire_row_tests!(DebugObjects);

    #[test]
    fn a_second_debug_object_is_refused_before_any_act() {
        let fake = FakeBackend::new();
        let first = created::<DebugObjects>(&fake, &operands::<DebugObjects>(None, true));
        let listed = fake.observe_objects(None).expect("listing");
        let error = failed(DebugObjects::create(
            &Run::new(&fake, &fake, FakeBackend::DEFAULT_ROOT),
            &operands::<DebugObjects>(None, true),
        ));
        assert_eq!(act_of(&error).verb, ActVerb::Create);
        assert_eq!(
            act_of(&error).object,
            ActObject::New {
                family: Family::Dpdbg,
                label: label::<DebugObjects>(),
            }
        );
        // A create sent to the fake would answer its no-space status instead.
        assert!(matches!(error.cause, Error::SingleObjectExists { object } if object == first));
        assert_eq!(fake.observe_objects(None).expect("listing"), listed);
    }

    #[test]
    fn a_create_naming_a_child_sends_nothing() {
        let fake = board();
        let error = failed(DebugObjects::create(
            &Run::new(&fake, &fake, FakeBackend::DEFAULT_ROOT),
            &operands::<DebugObjects>(Some(CHILD), true),
        ));
        assert_eq!(act_of(&error).verb, ActVerb::Create);
        assert_eq!(
            act_of(&error).object,
            ActObject::New {
                family: Family::Dpdbg,
                label: label::<DebugObjects>(),
            }
        );
        assert!(matches!(error.cause, Error::Config(_)));
        for container in [None, Some(CHILD)] {
            let listed = fake.observe_objects(container).expect("listing");
            assert!(
                !listed
                    .iter()
                    .any(|row| row.object.family() == Family::Dpdbg)
            );
        }
    }

    #[test]
    fn a_create_naming_the_root_container_is_the_root_create() {
        let fake = FakeBackend::new();
        let object = created::<DebugObjects>(
            &fake,
            &operands::<DebugObjects>(Some(FakeBackend::DEFAULT_ROOT), true),
        );
        assert_eq!(row(&fake, object).0, None);
    }

    #[test]
    fn a_create_naming_another_root_is_the_root_create() {
        let (fake, _) = board_on(RUN_ROOT);
        let object = created_on::<DebugObjects>(
            &fake,
            RUN_ROOT,
            &operands::<DebugObjects>(Some(RUN_ROOT), true),
        );
        assert_eq!(row(&fake, object).0, None);
        let listed = fake.observe_objects(Some(RUN_ROOT)).expect("listing");
        assert!(listed.iter().any(|row| row.object == object));
    }
}
