//! The lifecycle form a family of one shape takes: create, destroy, and a config that sets only
//! the label, written by one macro from one row per family (object-mutations task 3.2.1).
//!
//! A create and a destroy are left to the verdict; a config stamps the label and checks it on
//! the object's listing row (object-mutations design D5).

use dpaa2_api::core::model::{DprcId, ObjectRef};
use dpaa2_api::core::types::ConstructName;

/// What a create of a family acts with; a family with no create block takes `()`.
pub struct CreateOperands<Configuration> {
    /// The container the object is created in; `None` for the root.
    pub container: Option<DprcId>,
    /// The label the new object is stamped with.
    pub label: ConstructName,
    /// The family's create block.
    pub configuration: Configuration,
}

/// What a destroy of a family acts with.
pub struct DestroyOperands {
    /// The object to destroy.
    pub object: ObjectRef,
}

/// What a config that sets only the label acts with.
pub struct LabelOperands {
    /// The object to configure.
    pub object: ObjectRef,
    /// The label to stamp.
    pub label: ConstructName,
}

/// `label_config!(Family)` writes the config of the marker `Family` that sets only the label.
macro_rules! label_config {
    ($family:ident) => {
        impl $crate::orchestration::mutation::Config for $family {
            type Operands = $crate::orchestration::mutation::LabelOperands;

            fn object(operands: &Self::Operands) -> ::dpaa2_api::core::model::ObjectRef {
                operands.object
            }

            fn config<
                M: ::dpaa2_api::contract::McControl
                    + ::dpaa2_api::contract::WireRead
                    + ::dpaa2_api::contract::WireControl,
                K: ::dpaa2_api::contract::KernelControl,
            >(
                mc: &M,
                _kernel: &K,
                operands: &Self::Operands,
            ) -> Result<$crate::orchestration::mutation::Settled, ::dpaa2_api::contract::ActError>
            {
                $crate::orchestration::mutation::command::label_on_the_wire(
                    mc,
                    operands.object,
                    &operands.label,
                )
            }
        }
    };
}

pub(super) use label_config;

/// `lifecycle!(Family: Configuration => create |acting, container, operands| expr, destroy
/// |mc, object| expr; ...)` writes each family's marker type and its create, destroy and
/// label-only config; the create and destroy expressions are the family's own acts.
macro_rules! lifecycle {
    ($(
        $(#[$attribute:meta])*
        $family:ident: $configuration:ty =>
            create |$acting:ident, $container:ident, $given:ident| $create:expr,
            destroy |$mc:ident, $object:ident| $destroy:expr;
    )*) => {$(
        lifecycle!(@create $(#[$attribute])* $family:
            $crate::orchestration::mutation::CreateOperands<$configuration> => |mc, operands| {
                let $acting = ::dpaa2_api::contract::Acting::new(mc);
                let $container =
                    $crate::orchestration::mutation::command::child(operands.container);
                let $given = operands;
                let created = $create?;
                let settled = $crate::orchestration::mutation::Accepted::<
                    $crate::orchestration::mutation::command::Created,
                >::new(::dpaa2_api::contract::ActVerb::Create, created)
                .left_to_the_verdict();
                Ok((created, settled))
            });
        lifecycle!(@destroy $family => |$mc, $object| $destroy);
        $crate::orchestration::mutation::lifecycle::label_config!($family);
    )*};
    (@create $(#[$attribute:meta])* $family:ident: $operands:ty =>
        |$mc:ident, $given:ident| $create:expr) => {
        $(#[$attribute])*
        pub struct $family;

        impl $crate::orchestration::mutation::Create for $family {
            type Operands = $operands;

            fn container(operands: &Self::Operands) -> Option<::dpaa2_api::core::model::DprcId> {
                $crate::orchestration::mutation::command::child(operands.container)
            }

            fn create<
                M: ::dpaa2_api::contract::McControl
                    + ::dpaa2_api::contract::WireRead
                    + ::dpaa2_api::contract::WireControl,
                K: ::dpaa2_api::contract::KernelControl,
            >(
                $mc: &M,
                _kernel: &K,
                $given: &Self::Operands,
            ) -> Result<
                (::dpaa2_api::core::model::ObjectRef, $crate::orchestration::mutation::Settled),
                ::dpaa2_api::contract::ActError,
            > {
                $create
            }
        }
    };
    (@destroy $family:ident => |$mc:ident, $object:ident| $destroy:expr) => {
        impl $crate::orchestration::mutation::Destroy for $family {
            type Operands = $crate::orchestration::mutation::DestroyOperands;

            fn object(operands: &Self::Operands) -> ::dpaa2_api::core::model::ObjectRef {
                operands.object
            }

            fn destroy<
                M: ::dpaa2_api::contract::McControl
                    + ::dpaa2_api::contract::WireRead
                    + ::dpaa2_api::contract::WireControl,
                K: ::dpaa2_api::contract::KernelControl,
            >(
                mc: &M,
                _kernel: &K,
                operands: &Self::Operands,
            ) -> Result<$crate::orchestration::mutation::Settled, ::dpaa2_api::contract::ActError>
            {
                let $mc = mc;
                let $object = &operands.object;
                $destroy?;
                Ok($crate::orchestration::mutation::Accepted::<
                    $crate::orchestration::mutation::command::Destroyed,
                >::new(::dpaa2_api::contract::ActVerb::Destroy, operands.object)
                .left_to_the_verdict())
            }
        }
    };
}

pub(super) use lifecycle;
