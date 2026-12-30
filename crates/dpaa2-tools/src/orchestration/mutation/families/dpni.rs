//! The network interface family's object verbs: create and destroy (object-mutations design D1;
//! object-mutations design D3).
//!
//! Each verb issues its acts in order and stops at the first failure; nothing is undone
//! (object-mutations design D4).

use dpaa2_api::contract::{ActError, Acting, KernelControl, McControl, WireControl, WireRead};
use dpaa2_api::core::family::Family;
use dpaa2_api::core::model::{DpniId, DprcId, ObjectRef};
use dpaa2_api::core::types::ConstructName;
use dpaa2_api::families::dpni::DpniCfg;

use crate::orchestration::mutation::{Create, Destroy};

/// The network interface family, `dpni`.
pub struct NetworkInterfaces;

/// What a network interface create acts with.
pub struct CreateOperands {
    /// The container the interface is created in; `None` for the root.
    pub container: Option<DprcId>,
    /// The label the new interface is stamped with.
    pub label: ConstructName,
    /// The create block; its `root_container` is set from the placement, never read.
    pub configuration: DpniCfg,
}

/// What a network interface destroy acts with.
pub struct DestroyOperands {
    /// The interface to destroy.
    pub interface: DpniId,
}

fn interface_object(interface: DpniId) -> ObjectRef {
    ObjectRef::new(Family::Dpni, interface.into_inner())
}

/// The child container the operands name; `None` when the placement is the root.
fn child(operands: &CreateOperands) -> Option<DprcId> {
    operands
        .container
        .filter(|container| *container != DprcId::ROOT)
}

impl Create for NetworkInterfaces {
    type Operands = CreateOperands;

    fn container(operands: &CreateOperands) -> Option<DprcId> {
        child(operands)
    }

    // A root interface lands labelled and unplugged; a child's lands labelled and plugged in
    // that child (object-mutations design D1).
    fn create<M: McControl + WireRead + WireControl, K: KernelControl>(
        mc: &M,
        _kernel: &K,
        operands: &CreateOperands,
    ) -> Result<ObjectRef, ActError> {
        let placement = child(operands);
        let configuration = DpniCfg {
            root_container: placement.is_none(),
            ..operands.configuration.clone()
        };
        let acting = Acting::new(mc);
        let created = match placement {
            None => acting.create_dpni(&operands.label, &configuration)?,
            Some(container) => acting.create_dpni_in(container, &configuration, &operands.label)?,
        };
        Ok(interface_object(created))
    }
}

impl Destroy for NetworkInterfaces {
    type Operands = DestroyOperands;

    fn object(operands: &DestroyOperands) -> ObjectRef {
        interface_object(operands.interface)
    }

    fn destroy<M: McControl + WireRead + WireControl, K: KernelControl>(
        mc: &M,
        _kernel: &K,
        operands: &DestroyOperands,
    ) -> Result<(), ActError> {
        Acting::new(mc).destroy(operands.interface)
    }
}

#[cfg(test)]
mod tests {
    use dpaa2_api::contract::fake::FakeBackend;
    use dpaa2_api::families::dpni::{DpniObservation, NumTcs};
    use dpaa2_api::families::dprc;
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

    fn operands(container: Option<DprcId>, configuration: DpniCfg) -> CreateOperands {
        CreateOperands {
            container,
            label: ConstructName::from("eth0"),
            configuration,
        }
    }

    /// Creates through the verb, reading `container`'s listing, and gives the one object it adds.
    fn created(fake: &FakeBackend, operands: &CreateOperands) -> ObjectRef {
        let listing =
            ContainerListing::new(fake, NetworkInterfaces::container(operands), Family::Dpni);
        let verdict = create::<NetworkInterfaces, _, _, _>(listing, fake, fake, operands);
        let Ok(Verdict::Done {
            after: Reading::Held(listed),
        }) = verdict
        else {
            panic!("expected done, got {verdict:?}");
        };
        let [object] = listed[..] else {
            panic!("expected one listed interface, got {listed:?}");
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

    /// The root create's checks: listed unplugged and labelled in the root, observed with the
    /// block's read-back, and handed a block that names the root.
    fn assert_root_create(fake: &FakeBackend, object: ObjectRef, configuration: &DpniCfg) {
        let listed = row(fake, None, object).expect("the root lists the interface");
        assert!(!listed.plugged);
        assert_eq!(listed.label.as_str(), "eth0");
        let observed = fake.observe().expect("observe");
        let interface = observed
            .dpnis
            .iter()
            .find(|dpni| interface_object(dpni.id) == object)
            .expect("the interface is observed");
        assert_eq!(interface.label, Some(ConstructName::from("eth0")));
        assert_eq!(
            interface.cfg_observation,
            Some(DpniObservation::project(configuration))
        );
        let [(_, handed)] = &fake.created_cfgs()[..] else {
            panic!("expected one root create");
        };
        assert!(handed.root_container);
    }

    #[test]
    fn a_create_in_the_root_lists_the_interface_labelled_and_unplugged() {
        let fake = FakeBackend::new();
        let object = created(&fake, &operands(None, DpniCfg::defaults()));
        assert_root_create(&fake, object, &DpniCfg::defaults());
    }

    #[test]
    fn a_create_naming_the_root_container_is_the_root_create() {
        let fake = FakeBackend::new();
        let object = created(&fake, &operands(Some(DprcId::ROOT), DpniCfg::defaults()));
        assert_root_create(&fake, object, &DpniCfg::defaults());
    }

    #[test]
    fn a_create_in_a_child_lists_the_interface_plugged_there_only() {
        let fake = board();
        let object = created(&fake, &operands(Some(CHILD), DpniCfg::defaults()));
        let listed = row(&fake, Some(CHILD), object).expect("the child lists the interface");
        assert!(listed.plugged);
        assert_eq!(listed.label.as_str(), "eth0");
        assert_eq!(row(&fake, None, object), None);
        assert_eq!(fake.created_cfgs(), Vec::new());
    }

    #[test]
    fn a_create_hands_the_backend_a_non_default_field() {
        let fake = FakeBackend::new();
        let configuration = DpniCfg {
            num_tcs: NumTcs::new(4).expect("in the envelope"),
            ..DpniCfg::defaults()
        };
        let object = created(&fake, &operands(None, configuration));
        let observed = fake.observe().expect("observe");
        let interface = observed
            .dpnis
            .iter()
            .find(|dpni| interface_object(dpni.id) == object)
            .expect("the interface is observed");
        let read_back = interface.cfg_observation.as_ref().expect("a read-back");
        assert_eq!(read_back.num_tcs, NumTcs::new(4).expect("in the envelope"));
    }

    #[test]
    fn a_destroy_unlists_the_interface() {
        let fake = FakeBackend::new();
        let object = created(&fake, &operands(None, DpniCfg::defaults()));
        let interface = DpniId::new(object.ordinal());
        let verdict = destroy::<NetworkInterfaces, _, _, _>(
            Listing::new(&fake, None, object),
            &fake,
            &fake,
            &DestroyOperands { interface },
        );
        assert!(matches!(
            verdict,
            Ok(Verdict::Done {
                after: Reading::Missing
            })
        ));
        assert_eq!(holding(&fake, object).expect("the listings"), None);
    }

    #[test]
    fn a_destroy_of_an_interface_no_container_holds_sends_nothing() {
        let fake = board();
        let absent = DpniId::new(9);
        let verdict = destroy::<NetworkInterfaces, _, _, _>(
            Listing::new(&fake, None, interface_object(absent)),
            &fake,
            &fake,
            &DestroyOperands { interface: absent },
        );
        assert!(matches!(verdict, Ok(Verdict::Absent)));
        assert!(
            !fake
                .audit()
                .iter()
                .any(|entry| entry.starts_with("destroy:"))
        );
    }
}
