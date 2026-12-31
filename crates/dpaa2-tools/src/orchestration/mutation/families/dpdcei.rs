//! The compression engine family's object verbs: create, destroy and config of the `dpdcei`
//! (object-mutations design D1).
//!
//! The wire seam alone carries its create and destroy. A dpdcei has no endpoint, so its create
//! labels and plugs it unless told not to (ADR-0030).

use dpaa2_api::contract::CreateShape;
use dpaa2_api::families::dpdcei::DpdceiCfg;

use crate::orchestration::mutation::lifecycle::lifecycle;

lifecycle! {
    /// The compression engine family, `dpdcei`.
    CompressionEngines: leaf Dpdcei(DpdceiCfg) =>
        shape |configuration| CreateShape::Dpdcei(*configuration);
}

#[cfg(test)]
mod tests {
    use dpaa2_api::core::family::Family;
    use dpaa2_api::core::model::DprcId;
    use dpaa2_api::core::types::ConstructName;
    use dpaa2_api::families::dpdcei::{Engine, Priority};

    use super::*;
    use crate::orchestration::mutation::LeafCreateOperands;
    use crate::orchestration::mutation::lifecycle::tests::{WireRow, wire_row_tests};

    impl WireRow for CompressionEngines {
        const FAMILY: Family = Family::Dpdcei;

        fn operands(
            container: Option<DprcId>,
            label: ConstructName,
            plug: bool,
        ) -> LeafCreateOperands<DpdceiCfg> {
            LeafCreateOperands {
                container,
                label,
                configuration: DpdceiCfg {
                    engine: Engine::Compression,
                    priority: Priority::new(1).expect("in range"),
                },
                plug,
            }
        }
    }

    wire_row_tests!(CompressionEngines);
}
