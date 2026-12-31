//! The crypto interface family's object verbs: create, destroy and config of the `dpseci`
//! (object-mutations design D1).
//!
//! A create and a destroy are left to the verdict; a config stamps the label, the only
//! attribute that changes after create, and checks it on the listing row
//! (object-mutations design D5).

use dpaa2_api::contract::{
    ActError, ActVerb, Acting, KernelControl, McControl, WireControl, WireRead,
};
use dpaa2_api::core::model::{DprcId, ObjectRef};
use dpaa2_api::core::types::ConstructName;
use dpaa2_api::families::dpseci::DpseciCfg;

use crate::orchestration::mutation::command::{child, held_for, label_on_the_wire};
use crate::orchestration::mutation::{Accepted, Config, Create, Destroy, Settled};

/// The crypto interface family, `dpseci`.
pub struct CryptoInterfaces;

/// What a crypto interface create acts with.
pub struct CreateOperands {
    /// The container the interface is created in; `None` for the root.
    pub container: Option<DprcId>,
    /// The label the new interface is stamped with.
    pub label: ConstructName,
    /// The create block: the options, the queue count and each queue's priority.
    pub configuration: DpseciCfg,
}

/// What a crypto interface destroy acts with.
pub struct DestroyOperands {
    /// The interface to destroy.
    pub object: ObjectRef,
}

/// What a crypto interface config acts with.
pub struct ConfigOperands {
    /// The interface to configure.
    pub object: ObjectRef,
    /// The label to stamp.
    pub label: ConstructName,
}

/// What a create leaves: a new interface, left to the verdict.
struct Created;
/// What a destroy leaves: no interface, left to the verdict.
struct Destroyed;

impl Create for CryptoInterfaces {
    type Operands = CreateOperands;

    fn container(operands: &CreateOperands) -> Option<DprcId> {
        child(operands.container)
    }

    fn create<M: McControl + WireRead + WireControl, K: KernelControl>(
        mc: &M,
        _kernel: &K,
        operands: &CreateOperands,
    ) -> Result<(ObjectRef, Settled), ActError> {
        let created = Acting::new(mc).create_dpseci_in(
            child(operands.container),
            &operands.configuration,
            &operands.label,
        )?;
        let settled = Accepted::<Created>::new(ActVerb::Create, created).left_to_the_verdict();
        Ok((created, settled))
    }
}

impl Destroy for CryptoInterfaces {
    type Operands = DestroyOperands;

    fn object(operands: &DestroyOperands) -> ObjectRef {
        operands.object
    }

    fn destroy<M: McControl + WireRead + WireControl, K: KernelControl>(
        mc: &M,
        _kernel: &K,
        operands: &DestroyOperands,
    ) -> Result<Settled, ActError> {
        let (holder, _) = held_for(ActVerb::Destroy, mc, operands.object)?;
        Acting::new(mc).destroy_dpseci(child(Some(holder)), &operands.object)?;
        Ok(Accepted::<Destroyed>::new(ActVerb::Destroy, operands.object).left_to_the_verdict())
    }
}

impl Config for CryptoInterfaces {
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

#[cfg(test)]
mod tests {
    use dpaa2_api::contract::fake::FakeBackend;
    use dpaa2_api::contract::{ActObject, AttemptedAct};
    use dpaa2_api::core::error::Error;
    use dpaa2_api::core::family::Family;
    use dpaa2_api::families::dprc;
    use dpaa2_api::families::dpseci::{DpseciOpt, OptionMask};
    use dpaa2_api::families::pool_lifecycle::ObservedPoolObject;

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

    /// Creates one crypto interface labelled `sec0` through the verb in `container`.
    fn created(fake: &FakeBackend, container: Option<DprcId>) -> ObjectRef {
        let operands = CreateOperands {
            container,
            label: ConstructName::from("sec0"),
            configuration: DpseciCfg::new(
                OptionMask::empty().with_flag(DpseciOpt::HasCg),
                2,
                vec![2, 4],
            )
            .expect("a valid create block"),
        };
        let listing =
            ContainerListing::new(fake, CryptoInterfaces::container(&operands), Family::Dpseci);
        let verdict = create::<CryptoInterfaces, _, _, _>(listing, fake, fake, &operands);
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

    fn configured(
        fake: &FakeBackend,
        object: ObjectRef,
        label: ConstructName,
    ) -> Result<Settled, ActError> {
        CryptoInterfaces::config(fake, fake, &ConfigOperands { object, label })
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
    fn a_create_in_the_root_lists_one_crypto_interface_there() {
        let fake = FakeBackend::new();
        let object = created(&fake, None);
        assert_eq!(object.family(), Family::Dpseci);
        let listed = row(&fake, None, object).expect("the root lists the interface");
        assert_eq!(listed.label.as_str(), "sec0");
    }

    #[test]
    fn a_create_in_a_child_lists_the_crypto_interface_in_the_child_only() {
        let fake = board();
        let object = created(&fake, Some(CHILD));
        assert!(row(&fake, Some(CHILD), object).is_some());
        assert_eq!(row(&fake, None, object), None);
    }

    #[test]
    fn a_destroy_unlists_the_crypto_interface() {
        let fake = board();
        for container in [None, Some(CHILD)] {
            let object = created(&fake, container);
            let verdict = destroy::<CryptoInterfaces, _, _, _>(
                Listing::new(&fake, container, object),
                &fake,
                &fake,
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
    }

    // The holder read fails before any act, so the backend sees no destroy.
    #[test]
    fn a_destroy_of_a_crypto_interface_no_container_holds_sends_nothing() {
        let fake = board();
        let absent = ObjectRef::new(Family::Dpseci, 9);
        let error = failed(CryptoInterfaces::destroy(
            &fake,
            &fake,
            &DestroyOperands { object: absent },
        ));
        assert_eq!(act_of(&error).verb, ActVerb::Destroy);
        assert_eq!(act_of(&error).object, ActObject::Existing(absent));
        assert!(
            matches!(&error.cause, Error::Backend(detail) if detail.starts_with("no container holds"))
        );
        assert!(
            !fake
                .audit()
                .iter()
                .any(|entry| entry.starts_with("destroy:"))
        );
    }

    #[test]
    fn a_config_sets_the_label_the_listing_row_shows() {
        let fake = board();
        let object = created(&fake, Some(CHILD));
        configured(&fake, object, ConstructName::from("sec1")).expect("the config");
        let listed = row(&fake, Some(CHILD), object).expect("the child lists the interface");
        assert_eq!(listed.label.as_str(), "sec1");
    }

    #[test]
    fn a_wire_label_set_that_does_not_take_fails_the_config() {
        let fake = FakeBackend::new().with_wire_label_set_that_does_not_take();
        let object = created(&fake, None);
        let error = failed(configured(&fake, object, ConstructName::from("sec1")));
        assert_eq!(act_of(&error).verb, ActVerb::Config);
        assert_eq!(act_of(&error).object, ActObject::Existing(object));
        assert!(matches!(
            &error.cause,
            Error::LabelNotTaken { asked, read, .. } if asked.as_str() == "sec1" && read.as_str() == "sec0"
        ));
    }
}
