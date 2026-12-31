//! The pool families' object verbs: create, destroy and config of the buffer pool, the I/O
//! portal, the concentrator and the command portal (object-mutations design D1).
//!
//! Each verb is one act. A create and a destroy are left to the verdict; a config stamps the
//! label, the only attribute a pool object's config sets, and checks it on the object's
//! listing row (object-mutations design D5).

use dpaa2_api::contract::{
    ActError, ActVerb, Acting, KernelControl, McControl, WireControl, WireRead,
};
use dpaa2_api::core::model::{DprcId, ObjectRef};
use dpaa2_api::core::types::ConstructName;
use dpaa2_api::families::dpio::{DpioCfg, Priorities};

use crate::orchestration::mutation::command::label_on_the_wire;
use crate::orchestration::mutation::{Accepted, Config, Create, Destroy, Settled};

/// The buffer pool family, `dpbp`.
pub struct BufferPools;

/// The I/O portal family, `dpio`.
pub struct IoPortals;

/// The concentrator family, `dpcon`.
pub struct Concentrators;

/// The command portal family, `dpmcp`.
pub struct CommandPortals;

/// What a buffer pool or command portal create acts with.
pub struct CreateOperands {
    /// The container the object is created in; `None` for the root.
    pub container: Option<DprcId>,
    /// The label the new object is stamped with.
    pub label: ConstructName,
}

/// What a concentrator create acts with.
pub struct ConcentratorCreateOperands {
    /// The container the concentrator is created in; `None` for the root.
    pub container: Option<DprcId>,
    /// The label the new concentrator is stamped with.
    pub label: ConstructName,
    /// The number of priority levels.
    pub priorities: Priorities,
}

/// What an I/O portal create acts with.
pub struct IoPortalCreateOperands {
    /// The container the portal is created in; `None` for the root.
    pub container: Option<DprcId>,
    /// The label the new portal is stamped with.
    pub label: ConstructName,
    /// The create block: the channel mode and the number of priority levels.
    pub configuration: DpioCfg,
}

/// What a pool object destroy acts with.
pub struct DestroyOperands {
    /// The object to destroy.
    pub object: ObjectRef,
}

/// What a pool object config acts with.
pub struct ConfigOperands {
    /// The object to configure.
    pub object: ObjectRef,
    /// The label to stamp.
    pub label: ConstructName,
}

/// The child container `container` names; `None` when it is the root.
fn child(container: Option<DprcId>) -> Option<DprcId> {
    container.filter(|container| *container != DprcId::ROOT)
}

/// What a create leaves: a new object, left to the verdict.
struct Created;
/// What a destroy leaves: no object, left to the verdict.
struct Destroyed;

/// `pool_families!(Family: Operands => |acting, container, operands| create; ...)` writes each
/// family's create from its one create call, and the destroy and config the four share.
macro_rules! pool_families {
    ($($family:ident: $operands:ty => |$acting:ident, $container:ident, $given:ident| $create:expr;)*) => {$(
        impl Create for $family {
            type Operands = $operands;

            fn container(operands: &$operands) -> Option<DprcId> {
                child(operands.container)
            }

            fn create<M: McControl + WireRead + WireControl, K: KernelControl>(
                mc: &M,
                _kernel: &K,
                operands: &$operands,
            ) -> Result<(ObjectRef, Settled), ActError> {
                let $acting = Acting::new(mc);
                let $container = child(operands.container);
                let $given = operands;
                let created = $create?;
                let settled = Accepted::<Created>::new(ActVerb::Create, created).left_to_the_verdict();
                Ok((created, settled))
            }
        }

        impl Destroy for $family {
            type Operands = DestroyOperands;

            fn object(operands: &DestroyOperands) -> ObjectRef {
                operands.object
            }

            fn destroy<M: McControl + WireRead + WireControl, K: KernelControl>(
                mc: &M,
                _kernel: &K,
                operands: &DestroyOperands,
            ) -> Result<Settled, ActError> {
                Acting::new(mc).pool_destroy(&operands.object)?;
                Ok(Accepted::<Destroyed>::new(ActVerb::Destroy, operands.object).left_to_the_verdict())
            }
        }

        impl Config for $family {
            type Operands = ConfigOperands;

            fn object(operands: &ConfigOperands) -> ObjectRef {
                operands.object
            }

            fn config<M: McControl + WireRead + WireControl, K: KernelControl>(
                mc: &M,
                _kernel: &K,
                operands: &ConfigOperands,
            ) -> Result<Settled, ActError> {
                label_on_the_wire(mc, operands.object, &operands.label)
            }
        }
    )*};
}

pool_families! {
    BufferPools: CreateOperands => |acting, container, operands|
        acting.dpbp_create(container, &operands.label);
    IoPortals: IoPortalCreateOperands => |acting, container, operands|
        acting.dpio_create(container, operands.configuration, &operands.label);
    Concentrators: ConcentratorCreateOperands => |acting, container, operands|
        acting.dpcon_create(container, operands.priorities, &operands.label);
    CommandPortals: CreateOperands => |acting, container, operands|
        acting.dpmcp_create(container, &operands.label);
}

#[cfg(test)]
mod tests {
    use dpaa2_api::contract::fake::FakeBackend;
    use dpaa2_api::contract::{ActObject, AttemptedAct};
    use dpaa2_api::core::error::Error;
    use dpaa2_api::core::family::Family;
    use dpaa2_api::families::dprc;
    use dpaa2_api::families::pool_lifecycle::ObservedPoolObject;
    use dpaa2_mc::pool::{default_dpio_cfg, dpcon_default_priorities};

    use super::*;
    use crate::orchestration::mutation::{
        ContainerListing, Listing, Reading, Verdict, create, destroy, holding,
    };

    const CHILD: DprcId = DprcId::new(2);

    /// A fake board with one child container, `dprc.2`, made by the fake's own create.
    fn board() -> FakeBackend {
        let fake = FakeBackend::new();
        let child = fake
            .dprc_create(
                DprcId::ROOT,
                dprc::Options::DEFAULT,
                &ConstructName::from("neta"),
            )
            .expect("the child is created");
        assert_eq!(child, CHILD);
        fake
    }

    fn label() -> ConstructName {
        ConstructName::from("pool0")
    }

    /// Creates through family `F`'s verb, reading `container`'s listing of `family`, and gives
    /// the one object it adds.
    fn created<F: Create>(fake: &FakeBackend, operands: &F::Operands, family: Family) -> ObjectRef {
        let listing = ContainerListing::new(fake, F::container(operands), family);
        let verdict = create::<F, _, _, _>(listing, fake, fake, operands);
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

    /// One object of each pool family, created through its verb in `container`.
    fn each(fake: &FakeBackend, container: Option<DprcId>) -> [ObjectRef; 4] {
        let plain = CreateOperands {
            container,
            label: label(),
        };
        [
            created::<BufferPools>(fake, &plain, Family::Dpbp),
            created::<IoPortals>(
                fake,
                &IoPortalCreateOperands {
                    container,
                    label: label(),
                    configuration: default_dpio_cfg(),
                },
                Family::Dpio,
            ),
            created::<Concentrators>(
                fake,
                &ConcentratorCreateOperands {
                    container,
                    label: label(),
                    priorities: dpcon_default_priorities(),
                },
                Family::Dpcon,
            ),
            created::<CommandPortals>(fake, &plain, Family::Dpmcp),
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
        let operands = ConfigOperands { object, label };
        match object.family() {
            Family::Dpbp => BufferPools::config(fake, fake, &operands),
            Family::Dpio => IoPortals::config(fake, fake, &operands),
            Family::Dpcon => Concentrators::config(fake, fake, &operands),
            _ => CommandPortals::config(fake, fake, &operands),
        }
    }

    fn failed(result: Result<Settled, ActError>) -> ActError {
        match result {
            Ok(_) => panic!("expected a failure"),
            Err(error) => error,
        }
    }

    fn act_of(error: &ActError) -> &AttemptedAct {
        error.act.as_ref().expect("a failed verb names its act")
    }

    #[test]
    fn a_create_in_the_root_lists_the_object_labelled_and_plugged() {
        let fake = FakeBackend::new();
        for object in each(&fake, None) {
            assert_listed(&fake, None, object);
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
        let operands = CreateOperands {
            container: Some(DprcId::ROOT),
            label: label(),
        };
        assert_eq!(BufferPools::container(&operands), None);
        for object in each(&fake, Some(DprcId::ROOT)) {
            assert_listed(&fake, None, object);
        }
    }

    #[test]
    fn a_destroy_unlists_the_object() {
        let fake = FakeBackend::new();
        for object in each(&fake, None) {
            let listing = Listing::new(&fake, None, object);
            let operands = DestroyOperands { object };
            let verdict = match object.family() {
                Family::Dpbp => destroy::<BufferPools, _, _, _>(listing, &fake, &fake, &operands),
                Family::Dpio => destroy::<IoPortals, _, _, _>(listing, &fake, &fake, &operands),
                Family::Dpcon => {
                    destroy::<Concentrators, _, _, _>(listing, &fake, &fake, &operands)
                }
                _ => destroy::<CommandPortals, _, _, _>(listing, &fake, &fake, &operands),
            };
            assert!(matches!(
                verdict,
                Ok(Verdict::Done {
                    after: Reading::Missing
                })
            ));
            assert_eq!(holding(&fake, object).expect("the listings"), None);
        }
    }

    #[test]
    fn a_config_sets_the_label_and_the_listing_row_reads_it() {
        let fake = board();
        for object in each(&fake, Some(CHILD)) {
            configured(&fake, object, ConstructName::from("pool1")).expect("the config");
            let listed = row(&fake, Some(CHILD), object).expect("the child lists the object");
            assert_eq!(listed.label.as_str(), "pool1");
        }
    }

    #[test]
    fn a_wire_label_set_that_does_not_take_fails_the_config() {
        let fake = FakeBackend::new().with_wire_label_set_that_does_not_take();
        let [object, ..] = each(&fake, None);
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
}
