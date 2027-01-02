//! The lifecycle form a family of one shape takes: create, destroy, and a config that sets only
//! the label, written by one macro from one row per family (object-mutations task 3.2.1).
//!
//! A create and a destroy are left to the verdict; a config stamps the label and checks it on
//! the object's listing row (object-mutations design D5). A family carried by the wire seam
//! alone is created there unlabelled and unplugged, so its create labels it and, when the family
//! has no endpoint, plugs it, each act checked (ADR-0030).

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

/// What a create of a family with no endpoint acts with: its create plugs the object unless
/// told not to (ADR-0030).
pub struct LeafCreateOperands<Configuration> {
    /// The container the object is created in; `None` for the root.
    pub container: Option<DprcId>,
    /// The label the new object is stamped with.
    pub label: ConstructName,
    /// The family's create block.
    pub configuration: Configuration,
    /// Whether the new object is plugged.
    pub plug: bool,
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
                run: &$crate::orchestration::run::Run<M, K>,
                operands: &Self::Operands,
            ) -> Result<$crate::orchestration::mutation::Settled, ::dpaa2_api::contract::ActError>
            {
                $crate::orchestration::mutation::command::label_on_the_wire(
                    run,
                    operands.object,
                    &operands.label,
                )
            }
        }
    };
}

pub(super) use label_config;

/// `lifecycle!(...)` writes each family's marker type and its create, destroy and label-only
/// config, from rows of one of four kinds:
///
/// - `Family: Configuration => create |run, container, operands| expr, destroy |run, object|
///   expr;` names the family's own create and destroy, the create issued through the run.
/// - `Family: edge Kind(Configuration) => shape |configuration| expr;` is a family the wire seam
///   alone carries, with one endpoint: its create labels the object and leaves it unplugged.
/// - `Family: leaf Kind(Configuration) => shape |configuration| expr;` is such a family with no
///   endpoint: its create labels and plugs the object unless the operands say not to.
/// - `Family: leaf Kind(Configuration) => shape |configuration| expr, destroy |run, object|
///   expr;` is a family with no endpoint whose create rides the wire seam as a leaf row's does
///   and whose destroy is the family's own act.
///
/// A wire row's expression turns the configuration into the create shape; `Kind` names the
/// `Family` whose role the row must match, or it does not compile. An edge row, or a leaf row
/// that names no destroy, may end in `, unbind` to write the unbind of any driver.
macro_rules! lifecycle {
    ($(
        $(#[$attribute:meta])*
        $family:ident: leaf $kind:ident($configuration:ty) =>
            shape |$given:ident| $shape:expr, destroy |$run:ident, $object:ident| $destroy:expr;
    )*) => {$(
        lifecycle!(@leaf $kind);
        lifecycle!(@wire_create $(#[$attribute])* $family:
            $crate::orchestration::mutation::LeafCreateOperands<$configuration> =>
            |operands| ($given, $shape, operands.plug));
        lifecycle!(@destroy $family => |$run, $object| $destroy);
    )*};
    ($(
        $(#[$attribute:meta])*
        $family:ident: leaf $kind:ident($configuration:ty) =>
            shape |$given:ident| $shape:expr $(, $extra:ident)?;
    )*) => {$(
        lifecycle!(@leaf $kind);
        lifecycle!(@wire $(#[$attribute])* $family:
            $crate::orchestration::mutation::LeafCreateOperands<$configuration> =>
            |operands| ($given, $shape, operands.plug) $(, $extra)?);
    )*};
    ($(
        $(#[$attribute:meta])*
        $family:ident: edge $kind:ident($configuration:ty) =>
            shape |$given:ident| $shape:expr $(, $extra:ident)?;
    )*) => {$(
        const _: () = assert!(
            !matches!(
                ::dpaa2_api::core::family::Family::$kind.endpoint_role(),
                ::dpaa2_api::core::family::EndpointRole::Leaf
            ),
            "an edge row names a family with an endpoint",
        );
        lifecycle!(@wire $(#[$attribute])* $family:
            $crate::orchestration::mutation::CreateOperands<$configuration> =>
            |operands| ($given, $shape, false) $(, $extra)?);
    )*};
    ($(
        $(#[$attribute:meta])*
        $family:ident: $configuration:ty =>
            create |$creator:ident, $container:ident, $given:ident| $create:expr,
            destroy |$run:ident, $object:ident| $destroy:expr;
    )*) => {$(
        lifecycle!(@create $(#[$attribute])* $family:
            $crate::orchestration::mutation::CreateOperands<$configuration> =>
            |run, operands| {
                let $creator = run;
                let $container =
                    $crate::orchestration::mutation::command::child(run, operands.container);
                let $given = operands;
                let created = $create?;
                let settled = $crate::orchestration::mutation::Accepted::<
                    $crate::orchestration::mutation::command::Created,
                >::new(::dpaa2_api::contract::ActVerb::Create, created)
                .left_to_the_verdict();
                Ok((created, settled))
            });
        lifecycle!(@destroy $family => |$run, $object| $destroy);
        $crate::orchestration::mutation::lifecycle::label_config!($family);
    )*};
    (@leaf $kind:ident) => {
        const _: () = assert!(
            matches!(
                ::dpaa2_api::core::family::Family::$kind.endpoint_role(),
                ::dpaa2_api::core::family::EndpointRole::Leaf
            ),
            "a leaf row names a family with no endpoint",
        );
    };
    // The create through the wire seam, the wire destroy, the label-only config and, when the row
    // asks, the unbind.
    (@wire $(#[$attribute:meta])* $family:ident: $operands:ty =>
        |$given:ident| ($configuration:ident, $shape:expr, $plug:expr) $(, $extra:ident)?) => {
        lifecycle!(@wire_create $(#[$attribute])* $family: $operands =>
            |$given| ($configuration, $shape, $plug));
        lifecycle!(@destroy $family => |run, object|
            $crate::orchestration::mutation::command::destroy_on_the_wire(run.mc(), *object));
        $(lifecycle!(@$extra $family);)?
    };
    // The create through the wire seam and the label-only config.
    (@wire_create $(#[$attribute:meta])* $family:ident: $operands:ty =>
        |$given:ident| ($configuration:ident, $shape:expr, $plug:expr)) => {
        lifecycle!(@create $(#[$attribute])* $family: $operands => |run, $given| {
            let $configuration = &$given.configuration;
            $crate::orchestration::mutation::command::create_on_the_wire(
                run,
                $given.container,
                &$given.label,
                $shape,
                $plug,
            )
        });
        $crate::orchestration::mutation::lifecycle::label_config!($family);
    };
    (@unbind $family:ident) => {
        $crate::orchestration::mutation::command::object_unbind!($family);
    };
    (@create $(#[$attribute:meta])* $family:ident: $operands:ty =>
        |$run:ident, $given:ident| $create:expr) => {
        $(#[$attribute])*
        pub struct $family;

        impl $crate::orchestration::mutation::Create for $family {
            type Operands = $operands;

            fn container(operands: &Self::Operands) -> Option<::dpaa2_api::core::model::DprcId> {
                operands.container
            }

            fn create<
                M: ::dpaa2_api::contract::McControl
                    + ::dpaa2_api::contract::WireRead
                    + ::dpaa2_api::contract::WireControl,
                K: ::dpaa2_api::contract::KernelControl,
            >(
                $run: &$crate::orchestration::run::Run<M, K>,
                $given: &Self::Operands,
            ) -> Result<
                (::dpaa2_api::core::model::ObjectRef, $crate::orchestration::mutation::Settled),
                ::dpaa2_api::contract::ActError,
            > {
                $create
            }
        }
    };
    (@destroy $family:ident => |$run:ident, $object:ident| $destroy:expr) => {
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
                run: &$crate::orchestration::run::Run<M, K>,
                operands: &Self::Operands,
            ) -> Result<$crate::orchestration::mutation::Settled, ::dpaa2_api::contract::ActError>
            {
                let $run = run;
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

/// The wire rows' shared tests: one scenario each, generic over the row's marker, and the
/// helpers a family's own tests build on.
#[cfg(test)]
pub(crate) mod tests {
    use dpaa2_api::contract::fake::FakeBackend;
    use dpaa2_api::contract::{ActError, ActObject, ActVerb, AttemptedAct, McControl};
    use dpaa2_api::core::error::Error;
    use dpaa2_api::core::family::{EndpointRole, Family};
    use dpaa2_api::core::model::{DprcId, ObjectRef};
    use dpaa2_api::core::types::ConstructName;
    use dpaa2_api::families::dprc;
    use dpaa2_api::families::pool_lifecycle::{ObservedPoolObject, RawDriver, RawLabel};

    use crate::orchestration::mutation::{
        Config, ContainerListing, Create, Destroy, DestroyOperands, LabelOperands, Listing,
        Reading, Verdict, create, destroy, holding,
    };
    use crate::orchestration::run::Run;

    /// The child container [`board`] makes.
    pub(crate) const CHILD: DprcId = DprcId::new(2);

    /// A family carried by the wire seam alone, as its row writes it.
    pub(crate) trait WireRow:
        Create + Destroy<Operands = DestroyOperands> + Config<Operands = LabelOperands>
    {
        /// The row's family.
        const FAMILY: Family;

        /// The create operands in `container` labelled `label`, asking for the plug as `plug`
        /// where the row takes it.
        fn operands(
            container: Option<DprcId>,
            label: ConstructName,
            plug: bool,
        ) -> <Self as Create>::Operands;
    }

    /// The label a create of `F` stamps: the family name and `0`.
    pub(crate) fn label<F: WireRow>() -> ConstructName {
        ConstructName::from(format!("{}0", F::FAMILY).as_str())
    }

    /// The create operands of `F` in `container`, labelled by [`label`].
    pub(crate) fn operands<F: WireRow>(
        container: Option<DprcId>,
        plug: bool,
    ) -> <F as Create>::Operands {
        F::operands(container, label::<F>(), plug)
    }

    fn leaf<F: WireRow>() -> bool {
        matches!(F::FAMILY.endpoint_role(), EndpointRole::Leaf)
    }

    /// The root a run opens other than `dprc.1` (object-mutations task 3.9.2).
    pub(crate) const RUN_ROOT: DprcId = DprcId::new(5);

    /// A fake board with one child container, `dprc.2`, made by the fake's own create.
    pub(crate) fn board() -> FakeBackend {
        let (fake, child) = board_on(FakeBackend::DEFAULT_ROOT);
        assert_eq!(child, CHILD);
        fake
    }

    /// A fake board opened at `root` with one child container, made by the fake's own create.
    pub(crate) fn board_on(root: DprcId) -> (FakeBackend, DprcId) {
        let fake = FakeBackend::new().with_root(root);
        let child = fake
            .dprc_create(root, dprc::Options::DEFAULT, &ConstructName::from("neta"))
            .expect("the child is created");
        (fake, child)
    }

    /// Creates one object of `F` through the verb and gives the one object the listing adds.
    pub(crate) fn created<F: WireRow>(
        fake: &FakeBackend,
        operands: &<F as Create>::Operands,
    ) -> ObjectRef {
        created_on::<F>(fake, FakeBackend::DEFAULT_ROOT, operands)
    }

    /// [`created`] on a board opened at `root`.
    pub(crate) fn created_on<F: WireRow>(
        fake: &FakeBackend,
        root: DprcId,
        operands: &<F as Create>::Operands,
    ) -> ObjectRef {
        let listing = ContainerListing::new(fake, F::container(operands), F::FAMILY);
        let verdict = create::<F, _, _, _>(listing, &Run::new(fake, fake, root), operands);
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

    /// The container that holds `object` and its row.
    pub(crate) fn row(
        fake: &FakeBackend,
        object: ObjectRef,
    ) -> (Option<DprcId>, ObservedPoolObject) {
        holding(fake, object)
            .expect("the listings")
            .expect("a container holds the object")
    }

    pub(crate) fn failed<T>(result: Result<T, ActError>) -> ActError {
        match result {
            Ok(_) => panic!("expected a failure"),
            Err(error) => error,
        }
    }

    pub(crate) fn act_of(error: &ActError) -> &AttemptedAct {
        error.act.as_ref().expect("a failed verb names its act")
    }

    /// A create in the root lists the object labelled, plugged when its family has no endpoint.
    pub(crate) fn a_create_in_the_root_lists_the_object_labelled_and_plugged_by_role<F: WireRow>() {
        let fake = FakeBackend::new();
        let object = created::<F>(&fake, &operands::<F>(None, true));
        let (holder, listed) = row(&fake, object);
        assert_eq!(holder, None);
        assert_eq!(listed.label.as_str(), label::<F>().as_str());
        assert_eq!(listed.plugged, leaf::<F>());
    }

    /// A create told not to plug leaves the object unplugged.
    pub(crate) fn a_create_without_the_plug_leaves_the_object_unplugged<F: WireRow>() {
        let fake = FakeBackend::new();
        let object = created::<F>(&fake, &operands::<F>(None, false));
        let (_, listed) = row(&fake, object);
        assert_eq!(listed.label.as_str(), label::<F>().as_str());
        assert!(!listed.plugged);
    }

    /// A create in a child lists the object there; a family of the root only is refused.
    pub(crate) fn a_create_in_a_child_lists_the_object_there<F: WireRow>() {
        let fake = board();
        if F::FAMILY.root_only() {
            let error = failed(F::create(
                &Run::new(&fake, &fake, FakeBackend::DEFAULT_ROOT),
                &operands::<F>(Some(CHILD), true),
            ));
            assert_eq!(act_of(&error).verb, ActVerb::Create);
            return;
        }
        let object = created::<F>(&fake, &operands::<F>(Some(CHILD), true));
        let (holder, listed) = row(&fake, object);
        assert_eq!(holder, Some(CHILD));
        assert_eq!(listed.plugged, leaf::<F>());
    }

    /// `fake` with `object` listed plugged in `container`, held by a kernel driver when `bound`.
    pub(crate) fn seeded(
        fake: FakeBackend,
        container: DprcId,
        object: ObjectRef,
        bound: bool,
    ) -> FakeBackend {
        let row = ObservedPoolObject {
            object,
            label: RawLabel::from(""),
            plugged: true,
            drawn: false,
        };
        let fake = fake.with_pool_object(container, row);
        if bound {
            return fake.with_bound_object(object, RawDriver::from("held"));
        }
        fake
    }

    /// A plugging create of `F` in `container` is refused before any act while the kernel's
    /// driver holds `served` (object-mutations task 3.10).
    pub(crate) fn a_plug_the_driver_cannot_take_is_refused<F: WireRow>(
        fake: &FakeBackend,
        container: Option<DprcId>,
        served: ObjectRef,
    ) {
        a_plug_the_driver_cannot_take_is_refused_on::<F>(
            fake,
            FakeBackend::DEFAULT_ROOT,
            container,
            served,
        );
    }

    /// [`a_plug_the_driver_cannot_take_is_refused`] on a board opened at `root`.
    pub(crate) fn a_plug_the_driver_cannot_take_is_refused_on<F: WireRow>(
        fake: &FakeBackend,
        root: DprcId,
        container: Option<DprcId>,
        served: ObjectRef,
    ) {
        let listed = fake.observe_objects(container).expect("listing");
        let error = failed(F::create(
            &Run::new(fake, fake, root),
            &operands::<F>(container, true),
        ));
        assert_eq!(act_of(&error).verb, ActVerb::Create);
        assert_eq!(
            act_of(&error).object,
            ActObject::New {
                family: F::FAMILY,
                label: label::<F>(),
            }
        );
        assert!(
            matches!(error.cause, Error::DriverTakesNoNewObject { served: held } if held == served)
        );
        assert_eq!(fake.observe_objects(container).expect("listing"), listed);
        assert_eq!(fake.audit(), Vec::<String>::new());
    }

    /// A refused wire create names the create of the new object and lists nothing.
    pub(crate) fn a_refused_create_names_the_new_object_and_lists_nothing<F: WireRow>() {
        let fake = FakeBackend::new().with_wire_create_refusal();
        let error = failed(F::create(
            &Run::new(&fake, &fake, FakeBackend::DEFAULT_ROOT),
            &operands::<F>(None, true),
        ));
        assert_eq!(act_of(&error).verb, ActVerb::Create);
        assert_eq!(
            act_of(&error).object,
            ActObject::New {
                family: F::FAMILY,
                label: label::<F>(),
            }
        );
        assert_eq!(fake.observe_objects(None).expect("listing"), Vec::new());
    }

    /// A label the board does not show fails the create naming the label; no plug follows.
    pub(crate) fn a_label_that_does_not_take_fails_the_create_naming_the_label<F: WireRow>() {
        let fake = FakeBackend::new().with_wire_label_set_that_does_not_take();
        let error = failed(F::create(
            &Run::new(&fake, &fake, FakeBackend::DEFAULT_ROOT),
            &operands::<F>(None, true),
        ));
        assert_eq!(act_of(&error).verb, ActVerb::Config);
        assert!(matches!(error.cause, Error::LabelNotTaken { .. }));
        let [listed] = &fake.observe_objects(None).expect("listing")[..] else {
            panic!("the created object stands");
        };
        assert!(!listed.plugged, "nothing plugs it");
    }

    /// A plug the board does not show fails the create naming the plug and leaves the object
    /// labelled; a family with an endpoint sends no plug, so its create is done unplugged.
    pub(crate) fn a_plug_that_does_not_take_fails_the_create_naming_the_plug<F: WireRow>() {
        let fake = FakeBackend::new().with_assign_that_does_not_take();
        if !leaf::<F>() {
            let object = created::<F>(&fake, &operands::<F>(None, true));
            assert!(!row(&fake, object).1.plugged);
            return;
        }
        let error = failed(F::create(
            &Run::new(&fake, &fake, FakeBackend::DEFAULT_ROOT),
            &operands::<F>(None, true),
        ));
        assert_eq!(act_of(&error).verb, ActVerb::Assign);
        let ActObject::Existing(object) = act_of(&error).object else {
            panic!("the plug acts on the created object");
        };
        assert!(matches!(
            error.cause,
            Error::PlacementNotTaken { plugged: false, .. }
        ));
        assert_eq!(row(&fake, object).1.label.as_str(), label::<F>().as_str());
    }

    /// A destroy unlists the object.
    pub(crate) fn a_destroy_unlists_the_object<F: WireRow>() {
        let fake = FakeBackend::new();
        let object = created::<F>(&fake, &operands::<F>(None, true));
        let verdict = destroy::<F, _, _, _>(
            Listing::new(&fake, None, object),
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

    /// A config relabels the object.
    pub(crate) fn a_config_relabels_the_object<F: WireRow>() {
        let fake = FakeBackend::new();
        let object = created::<F>(&fake, &operands::<F>(None, true));
        let label = ConstructName::from("relabelled");
        F::config(
            &Run::new(&fake, &fake, FakeBackend::DEFAULT_ROOT),
            &LabelOperands { object, label },
        )
        .expect("the config");
        assert_eq!(row(&fake, object).1.label.as_str(), "relabelled");
    }

    /// `wire_row_tests!(Marker)` runs every shared scenario for the wire row `Marker`, one test
    /// each.
    macro_rules! wire_row_tests {
        ($marker:ty) => {
            wire_row_tests!(@each $marker:
                a_create_in_the_root_lists_the_object_labelled_and_plugged_by_role,
                a_create_without_the_plug_leaves_the_object_unplugged,
                a_create_in_a_child_lists_the_object_there,
                a_refused_create_names_the_new_object_and_lists_nothing,
                a_label_that_does_not_take_fails_the_create_naming_the_label,
                a_plug_that_does_not_take_fails_the_create_naming_the_plug,
                a_destroy_unlists_the_object,
                a_config_relabels_the_object,
            );
        };
        (@each $marker:ty: $($scenario:ident,)*) => {$(
            #[test]
            fn $scenario() {
                $crate::orchestration::mutation::lifecycle::tests::$scenario::<$marker>();
            }
        )*};
    }

    pub(crate) use wire_row_tests;
}
