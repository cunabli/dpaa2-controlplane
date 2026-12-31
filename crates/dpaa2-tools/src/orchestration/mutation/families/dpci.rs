//! The communication interface family's object verbs: create, destroy and config of the `dpci`
//! (object-mutations design D1).
//!
//! The wire seam alone carries its create and destroy. A dpci has one endpoint, so its create
//! labels it and leaves it unplugged for its connect to plug (ADR-0030).

use dpaa2_api::contract::CreateShape;
use dpaa2_api::families::dpci::Priorities;

use crate::orchestration::mutation::lifecycle::lifecycle;

lifecycle! {
    /// The communication interface family, `dpci`.
    CommunicationInterfaces: edge Dpci(Priorities) =>
        shape |priorities| CreateShape::Dpci(*priorities);
}

#[cfg(test)]
mod tests {
    use dpaa2_api::core::family::Family;
    use dpaa2_api::core::model::DprcId;
    use dpaa2_api::core::types::ConstructName;

    use super::*;
    use crate::orchestration::mutation::CreateOperands;
    use crate::orchestration::mutation::lifecycle::tests::{WireRow, wire_row_tests};

    impl WireRow for CommunicationInterfaces {
        const FAMILY: Family = Family::Dpci;

        fn operands(
            container: Option<DprcId>,
            label: ConstructName,
            _plug: bool,
        ) -> CreateOperands<Priorities> {
            CreateOperands {
                container,
                label,
                configuration: Priorities::new(2).expect("in range"),
            }
        }
    }

    wire_row_tests!(CommunicationInterfaces);
}
