//! The family table: one row per family, listing the mutating verbs the library carries for it
//! (object-mutations design D1; object-mutations design D7).

use dpaa2_api::contract::ActVerb;
use dpaa2_api::core::family::Family;

/// `families!(Family: [], Family as Type: [Verb, ...], ...)` writes `TABLE`, each row's family
/// and its verbs in order. A row that lists a verb names its family type by path, and the table
/// does not compile unless that type implements each listed verb's trait.
macro_rules! families {
    ($($family:ident $(as $type:ty)?: [$($verb:ident),* $(,)?]),* $(,)?) => {
        /// Each family and the mutating verbs the library carries for it, in table order.
        pub const TABLE: &[(Family, &[ActVerb])] = &[$((Family::$family, &[$(ActVerb::$verb),*])),*];

        $(families!(@row $family $(as $type)?: [$($verb),*]);)*
    };
    (@row $family:ident: []) => {};
    (@row $family:ident as $type:ty: [$($verb:ident),+]) => {
        $(const _: () = {
            const fn implements<T: $crate::orchestration::mutation::$verb>() {}
            implements::<$type>();
        };)+
    };
}

families! {
    Dprc as super::families::dprc::Containers: [Create, Destroy, Assign, Unassign, Config, Bind, Unbind],
    Dpni as super::families::dpni::NetworkInterfaces: [Create, Destroy, Connect, Disconnect, Config, Bind, Unbind],
    Dpmac as super::families::dpmac::MacPorts: [Config],
    Dpbp as super::families::pool::BufferPools: [Create, Destroy, Config],
    Dpio as super::families::pool::IoPortals: [Create, Destroy, Config],
    Dpcon as super::families::pool::Concentrators: [Create, Destroy, Config],
    Dpmcp as super::families::pool::CommandPortals: [Create, Destroy, Config],
    Dpseci as super::families::dpseci::CryptoInterfaces: [Create, Destroy, Config],
    Dpsw as super::families::dpsw::Switches: [Create, Destroy, Connect, Disconnect, Config, Unbind],
    Dpdmux as super::families::dpdmux::Demuxes: [Create, Destroy, Connect, Disconnect, Config, Unbind],
    Dpaiop: [],
    Dpci as super::families::dpci::CommunicationInterfaces: [Create, Destroy, Connect, Disconnect, Config],
    Dpdcei as super::families::dpdcei::CompressionEngines: [Create, Destroy, Config],
    Dpdmai as super::families::dpdmai::DmaInterfaces: [Create, Destroy, Config],
    Dprtc as super::families::dprtc::Clocks: [Create, Destroy, Config, Unbind],
    Dpdbg as super::families::dpdbg::DebugObjects: [Create, Destroy, Config],
}

#[cfg(test)]
mod tests {
    use dpaa2_api::contract::{ActError, ActVerb, KernelControl, McControl, WireControl, WireRead};
    use dpaa2_api::core::family::{ALL_FAMILIES, Family};
    use dpaa2_api::core::model::ObjectRef;

    use super::super::{Accepted, Destroy, Settled};
    use crate::orchestration::run::Run;

    /// A family that carries `destroy`, to list in a row.
    struct Pool;

    impl Destroy for Pool {
        type Operands = ObjectRef;

        fn object(operands: &ObjectRef) -> ObjectRef {
            *operands
        }

        fn destroy<M: McControl + WireRead + WireControl, K: KernelControl>(
            _run: &Run<M, K>,
            operands: &ObjectRef,
        ) -> Result<Settled, ActError> {
            Ok(Accepted::<()>::new(ActVerb::Destroy, *operands).left_to_the_verdict())
        }
    }

    mod listed {
        use dpaa2_api::contract::ActVerb;
        use dpaa2_api::core::family::Family;

        families! {
            Dprc: [],
            Dpbp as super::Pool: [Destroy],
        }
    }

    #[test]
    fn the_rows_cover_every_family_once_in_order() {
        let families: Vec<Family> = super::TABLE.iter().map(|(family, _)| *family).collect();
        assert_eq!(families, ALL_FAMILIES);
    }

    #[test]
    fn a_row_lists_the_verbs_its_family_type_implements() {
        assert_eq!(
            listed::TABLE,
            [
                (Family::Dprc, &[][..]),
                (Family::Dpbp, &[ActVerb::Destroy][..])
            ]
        );
    }
}
