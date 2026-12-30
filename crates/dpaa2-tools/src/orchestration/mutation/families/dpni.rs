//! The network interface family's object verbs: create, destroy, connect, which plugs what it
//! connects unless told not to, and disconnect (object-mutations design D1; object-mutations design D3).
//!
//! Each verb issues its acts in order and stops at the first failure; nothing is undone
//! (object-mutations design D4).

use dpaa2_api::contract::{ActError, Acting, KernelControl, McControl, WireControl, WireRead};
use dpaa2_api::core::family::Family;
use dpaa2_api::core::model::{DpmacId, DpniId, DprcId, ObjectRef};
use dpaa2_api::core::types::ConstructName;
use dpaa2_api::families::dpni::DpniCfg;
use dpaa2_api::plan::connect::CONNECT_ANCESTOR;

use super::dprc::held_for_assign;
use crate::orchestration::mutation::{Connect, Create, Destroy, Disconnect};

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

/// What a network interface can be connected to from its own verb.
///
/// A switch or demux port is not a peer here: a bare demux name is the uplink the firmware
/// cannot undo (ADR-0009).
pub enum Peer {
    /// A port, `dpmac.N`.
    Port(DpmacId),
    /// Another network interface, `dpni.N`.
    Interface(DpniId),
}

/// What a network interface connect acts with.
pub struct ConnectOperands {
    /// The interface to connect.
    pub interface: DpniId,
    /// What the interface is connected to.
    pub peer: Peer,
    /// Whether the interfaces not yet plugged are plugged before the connect.
    pub plug: bool,
}

/// What a network interface disconnect acts with.
pub struct DisconnectOperands {
    /// The interface whose connection is broken.
    pub interface: DpniId,
}

fn peer_object(peer: &Peer) -> ObjectRef {
    match peer {
        Peer::Port(port) => ObjectRef::new(Family::Dpmac, port.into_inner()),
        Peer::Interface(interface) => interface_object(*interface),
    }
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

// Each unplugged interface of the edge is plugged where it is held, then one connect is issued;
// the firmware refuses what it cannot connect (object-mutations design D3).
impl Connect for NetworkInterfaces {
    type Operands = ConnectOperands;

    fn object(operands: &ConnectOperands) -> ObjectRef {
        interface_object(operands.interface)
    }

    fn connect<M: McControl + WireRead + WireControl, K: KernelControl>(
        mc: &M,
        _kernel: &K,
        operands: &ConnectOperands,
    ) -> Result<(), ActError> {
        let acting = Acting::new(mc);
        if operands.plug {
            let peer = match operands.peer {
                Peer::Interface(peer) => Some(peer),
                Peer::Port(_) => None,
            };
            for interface in std::iter::once(operands.interface).chain(peer) {
                let object = interface_object(interface);
                let (holder, row) = held_for_assign(mc, object)?;
                if !row.plugged {
                    acting.dprc_assign(holder, object, None, Some(true))?;
                }
            }
        }
        acting.dprc_connect(
            CONNECT_ANCESTOR,
            operands.interface,
            peer_object(&operands.peer),
        )
    }
}

impl Disconnect for NetworkInterfaces {
    type Operands = DisconnectOperands;

    fn object(operands: &DisconnectOperands) -> ObjectRef {
        interface_object(operands.interface)
    }

    fn disconnect<M: McControl + WireRead + WireControl, K: KernelControl>(
        mc: &M,
        _kernel: &K,
        operands: &DisconnectOperands,
    ) -> Result<(), ActError> {
        Acting::new(mc).dprc_disconnect(CONNECT_ANCESTOR, operands.interface)
    }
}

#[cfg(test)]
mod tests {
    use dpaa2_api::contract::fake::FakeBackend;
    use dpaa2_api::contract::{ActObject, ActVerb, AttemptedAct};
    use dpaa2_api::core::error::Error;
    use dpaa2_api::families::dpni::{DpniObservation, NumTcs};
    use dpaa2_api::families::dprc;
    use dpaa2_api::families::pool_lifecycle::ObservedPoolObject;

    use super::*;
    use crate::orchestration::mutation::{
        ContainerListing, Listing, Reading, Verdict, connect, create, destroy, disconnect, holding,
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

    const PORT: DpmacId = DpmacId::new(7);

    fn port() -> ObjectRef {
        peer_object(&Peer::Port(PORT))
    }

    fn refused() -> Error {
        Error::McStatus { status: 0x6 }
    }

    /// A root interface made through the create verb.
    fn interface(fake: &FakeBackend) -> DpniId {
        DpniId::new(created(fake, &operands(None, DpniCfg::defaults())).ordinal())
    }

    /// Connects `interface` to `peer` through the verb, reading the interface's listing.
    fn connected(
        fake: &FakeBackend,
        interface: DpniId,
        peer: Peer,
    ) -> Result<Verdict<(), Error>, Error> {
        connect::<NetworkInterfaces, _, _, _>(
            Listing::new(fake, None, interface_object(interface)),
            fake,
            fake,
            &ConnectOperands {
                interface,
                peer,
                plug: true,
            },
        )
    }

    /// Whether the board's row of `interface` reads plugged.
    fn plugged(fake: &FakeBackend, interface: DpniId) -> bool {
        let (_, row) = holding(fake, interface_object(interface))
            .expect("the listings")
            .expect("a container holds the interface");
        row.plugged
    }

    fn connection(fake: &FakeBackend, interface: DpniId) -> Option<ObjectRef> {
        fake.dprc_get_connection(interface).expect("the connection")
    }

    #[test]
    fn a_connect_to_a_port_reads_back_the_port() {
        let fake = FakeBackend::new();
        let interface = interface(&fake);
        assert!(!plugged(&fake, interface));
        let verdict = connected(&fake, interface, Peer::Port(PORT));
        assert!(matches!(verdict, Ok(Verdict::Done { .. })), "{verdict:?}");
        assert!(plugged(&fake, interface));
        assert_eq!(connection(&fake, interface), Some(port()));
    }

    #[test]
    fn a_connect_of_a_plugged_child_interface_keeps_it_plugged() {
        let fake = board();
        let interface =
            DpniId::new(created(&fake, &operands(Some(CHILD), DpniCfg::defaults())).ordinal());
        let operands = ConnectOperands {
            interface,
            peer: Peer::Port(PORT),
            plug: true,
        };
        NetworkInterfaces::connect(&fake, &fake, &operands).expect("the connect");
        assert!(plugged(&fake, interface));
        assert_eq!(connection(&fake, interface), Some(port()));
    }

    #[test]
    fn a_connect_without_the_plug_leaves_the_interface_unplugged() {
        let fake = FakeBackend::new();
        let interface = interface(&fake);
        let operands = ConnectOperands {
            interface,
            peer: Peer::Port(PORT),
            plug: false,
        };
        NetworkInterfaces::connect(&fake, &fake, &operands).expect("the connect");
        assert!(!plugged(&fake, interface));
        assert_eq!(connection(&fake, interface), Some(port()));
    }

    #[test]
    fn a_connect_to_an_interface_no_container_holds_sends_no_connect() {
        let fake = FakeBackend::new();
        let interface = interface(&fake);
        let absent = DpniId::new(9);
        let operands = ConnectOperands {
            interface,
            peer: Peer::Interface(absent),
            plug: true,
        };
        let error = NetworkInterfaces::connect(&fake, &fake, &operands).expect_err("a refusal");
        let act = error.act.as_ref().expect("a failed verb names its act");
        assert_eq!(act.verb, ActVerb::Assign);
        assert_eq!(act.object, ActObject::Existing(interface_object(absent)));
        assert_eq!(connection(&fake, interface), None);
    }

    #[test]
    fn a_connect_to_an_interface_reads_back_from_both_ends() {
        let fake = board();
        let first = interface(&fake);
        let second =
            DpniId::new(created(&fake, &operands(Some(CHILD), DpniCfg::defaults())).ordinal());
        let verdict = connected(&fake, first, Peer::Interface(second));
        assert!(matches!(verdict, Ok(Verdict::Done { .. })), "{verdict:?}");
        assert!(plugged(&fake, first) && plugged(&fake, second));
        assert_eq!(connection(&fake, first), Some(interface_object(second)));
        assert_eq!(connection(&fake, second), Some(interface_object(first)));
    }

    #[test]
    fn a_connect_of_an_interface_facing_another_peer_is_refused_unchanged() {
        let fake = FakeBackend::new();
        let interface = interface(&fake);
        let other = DpmacId::new(8);
        connected(&fake, interface, Peer::Port(PORT)).expect("the first connect");
        let verdict = connected(&fake, interface, Peer::Port(other));
        let Ok(Verdict::RefusedUnchanged { error, .. }) = verdict else {
            panic!("expected a refused, unchanged verdict, got {verdict:?}");
        };
        let act: &AttemptedAct = error.act.as_ref().expect("a failed verb names its act");
        assert_eq!(act.verb, ActVerb::Connect);
        assert_eq!(act.object, ActObject::Existing(interface_object(interface)));
        assert_eq!(act.peer, Some(peer_object(&Peer::Port(other))));
        assert_eq!(connection(&fake, interface), Some(port()));
    }

    #[test]
    fn a_refused_connect_that_connects_returns_the_error_and_leaves_the_edge() {
        let fake = FakeBackend::new().with_connect_refusal_that_connects(refused);
        let interface = interface(&fake);
        let operands = ConnectOperands {
            interface,
            peer: Peer::Port(PORT),
            plug: true,
        };
        let error = NetworkInterfaces::connect(&fake, &fake, &operands).expect_err("a refusal");
        let act = error.act.as_ref().expect("a failed verb names its act");
        assert_eq!(act.verb, ActVerb::Connect);
        assert!(plugged(&fake, interface));
        assert_eq!(connection(&fake, interface), Some(port()));
    }

    #[test]
    fn a_disconnect_leaves_both_ends_unconnected() {
        let fake = board();
        let first = interface(&fake);
        let second =
            DpniId::new(created(&fake, &operands(Some(CHILD), DpniCfg::defaults())).ordinal());
        connected(&fake, first, Peer::Interface(second)).expect("the connect");
        let verdict = disconnect::<NetworkInterfaces, _, _, _>(
            Listing::new(&fake, None, interface_object(first)),
            &fake,
            &fake,
            &DisconnectOperands { interface: first },
        );
        assert!(matches!(verdict, Ok(Verdict::Done { .. })), "{verdict:?}");
        assert_eq!(connection(&fake, first), None);
        assert_eq!(connection(&fake, second), None);
    }

    #[test]
    fn a_connect_of_an_interface_no_container_holds_sends_nothing() {
        let fake = board();
        let absent = DpniId::new(9);
        let verdict = connected(&fake, absent, Peer::Port(PORT));
        assert!(matches!(verdict, Ok(Verdict::Absent)));
        assert_eq!(connection(&fake, absent), None);
    }
}
