//! The DMA interface family's object verbs: create, destroy and config of the `dpdmai`
//! (object-mutations design D1).
//!
//! The wire seam alone carries its create and destroy. A dpdmai has no endpoint, so its create
//! labels and plugs it unless told not to (ADR-0030).

use dpaa2_api::contract::CreateShape;
use dpaa2_api::families::dpdmai::DpdmaiCfg;

use crate::orchestration::mutation::lifecycle::lifecycle;

lifecycle! {
    /// The DMA interface family, `dpdmai`.
    DmaInterfaces: leaf Dpdmai(DpdmaiCfg) =>
        shape |configuration| CreateShape::Dpdmai(*configuration);
}

#[cfg(test)]
mod tests {
    use dpaa2_api::contract::fake::FakeBackend;
    use dpaa2_api::core::family::Family;
    use dpaa2_api::core::model::{DprcId, ObjectRef};
    use dpaa2_api::core::types::ConstructName;
    use dpaa2_api::families::dpdmai::{NumQueues, Priority};

    use super::*;

    use crate::orchestration::mutation::lifecycle::tests::{
        WireRow, operands, seeded, wire_row_tests,
    };
    use crate::orchestration::mutation::{Create, LeafCreateOperands};
    use crate::orchestration::run::Run;

    impl WireRow for DmaInterfaces {
        const FAMILY: Family = Family::Dpdmai;

        fn operands(
            container: Option<DprcId>,
            label: ConstructName,
            plug: bool,
        ) -> LeafCreateOperands<DpdmaiCfg> {
            LeafCreateOperands {
                container,
                label,
                configuration: DpdmaiCfg {
                    priorities: [Priority::new(1).expect("in range"); 2],
                    num_queues: NumQueues::new(2).expect("in range"),
                },
                plug,
            }
        }
    }

    wire_row_tests!(DmaInterfaces);

    // object-mutations task 3.10: the rule reads the driver, and no driver holds this one.
    #[test]
    fn a_plug_beside_a_dma_interface_no_driver_holds_is_done() {
        let unbound = ObjectRef::new(Family::Dpdmai, 0);
        let fake = seeded(
            FakeBackend::new(),
            FakeBackend::DEFAULT_ROOT,
            unbound,
            false,
        );
        DmaInterfaces::create(
            &Run::new(&fake, &fake, FakeBackend::DEFAULT_ROOT),
            &operands::<DmaInterfaces>(None, true),
        )
        .expect("the create");
    }
}
