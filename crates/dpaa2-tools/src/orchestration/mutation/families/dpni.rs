//! The network interface family's object verbs: create, destroy, connect, which plugs what it
//! connects unless told not to, disconnect, config, bind and unbind (object-mutations design D1;
//! object-mutations design D3).
//!
//! Each verb issues its acts in order and stops at the first failure; nothing is undone
//! (object-mutations design D4). Each accepted act is checked against the board before the
//! next, and one the board does not show fails its verb (object-mutations design D5).

use dpaa2_api::contract::{
    ActError, ActVerb, Acting, KernelControl, McControl, WireControl, WireRead,
};
use dpaa2_api::core::error::Error;
use dpaa2_api::core::family::Family;
use dpaa2_api::core::model::{BindProbe, DpmacId, DpniId, DprcId, MacAddr, ObjectRef};
use dpaa2_api::core::types::ConstructName;
use dpaa2_api::families::dpmac::mac_read_back_observed;
use dpaa2_api::families::dpni::DpniCfg;
use dpaa2_api::plan::connect::CONNECT_ANCESTOR;
use dpaa2_mc::probe::observe_bind_probe;

use super::dprc::{held_for, nothing_asked, placement, released};
use crate::orchestration::mutation::{
    Accepted, Bind, Config, Connect, Create, Destroy, Disconnect, Finding, Settled, Shown, Unbind,
};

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

/// What a network interface config acts with; each attribute is set only when given.
pub struct ConfigOperands {
    /// The interface to configure.
    pub interface: DpniId,
    /// The label to stamp.
    pub label: Option<ConstructName>,
    /// The MAC to set.
    pub mac: Option<MacAddr>,
}

/// What a network interface bind acts with.
pub struct BindOperands {
    /// The interface to hand to its kernel driver.
    pub interface: DpniId,
}

/// What a network interface unbind acts with.
pub struct UnbindOperands {
    /// The interface to take from its driver.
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

/// What a create leaves: a new interface, left to the verdict.
struct Created;
/// What a destroy leaves: no interface, left to the verdict.
struct Destroyed;
/// What a plug leaves: the interface's row plugged.
struct Plugged;
/// What a connect leaves: the interface connected to the peer.
struct Connected;
/// What a disconnect leaves: the interface connected to nothing.
struct Disconnected;
/// What a label set leaves: the label on the interface's row.
struct Labelled;
/// What a MAC set leaves: the MAC the interface reads.
struct Addressed;
/// What a bind leaves: the kernel driver bound.
struct Bound;
/// What an unbind leaves: no driver.
struct Released;

/// How the plug of one interface of an edge was settled before the connect.
enum Plug {
    /// Plugged by this connect, and the board shows it.
    Shown(Shown<Plugged>),
    /// Read plugged already; no plug was sent.
    AlreadyPlugged,
    /// The operands asked for no plug.
    NotAsked,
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
    ) -> Result<(ObjectRef, Settled), ActError> {
        let placement = child(operands);
        let configuration = DpniCfg {
            root_container: placement.is_none(),
            ..operands.configuration.clone()
        };
        let acting = Acting::new(mc);
        let created = interface_object(match placement {
            None => acting.create_dpni(&operands.label, &configuration)?,
            Some(container) => acting.create_dpni_in(container, &configuration, &operands.label)?,
        });
        let settled = Accepted::<Created>::new(ActVerb::Create, created).left_to_the_verdict();
        Ok((created, settled))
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
    ) -> Result<Settled, ActError> {
        Acting::new(mc).destroy(operands.interface)?;
        let object = interface_object(operands.interface);
        Ok(Accepted::<Destroyed>::new(ActVerb::Destroy, object).left_to_the_verdict())
    }
}

/// Plugs `interface` where it is held when `asked` and its row reads unplugged.
fn plug<M: McControl + ?Sized>(mc: &M, interface: DpniId, asked: bool) -> Result<Plug, ActError> {
    if !asked {
        return Ok(Plug::NotAsked);
    }
    let object = interface_object(interface);
    let (holder, row) = held_for(ActVerb::Assign, mc, object)?;
    if row.plugged {
        return Ok(Plug::AlreadyPlugged);
    }
    Acting::new(mc).dprc_assign(holder, object, None, Some(true))?;
    Accepted::<Plugged>::new(ActVerb::Assign, object)
        .check(placement(mc, object, None, Some(true)))
        .map(Plug::Shown)
}

/// Whether `interface` reads connected to `asked`, or to nothing when `asked` is `None`.
fn connection<M: McControl + ?Sized>(
    mc: &M,
    interface: DpniId,
    asked: Option<ObjectRef>,
) -> Result<Finding, Error> {
    let read = mc.dprc_get_connection(interface)?;
    let object = interface_object(interface);
    Ok(match (asked, read) {
        (None, None) => Finding::Shows,
        (None, Some(peer)) => Finding::Differs(Error::StillConnected { object, peer }),
        (Some(asked), read) if read == Some(asked) => Finding::Shows,
        (Some(asked), _) => Finding::Differs(Error::ConnectionNotTaken { object, asked }),
    })
}

/// The connect act, which takes the plug of each interface of the edge: it cannot be sent
/// before the plug is settled (models/orchestration/mutation.qnt invariant (h)).
fn connect_edge<M: McControl + ?Sized>(
    mc: &M,
    operands: &ConnectOperands,
    _interface: &Plug,
    _peer: Option<&Plug>,
) -> Result<Settled, ActError> {
    let peer = peer_object(&operands.peer);
    Acting::new(mc).dprc_connect(CONNECT_ANCESTOR, operands.interface, peer)?;
    Accepted::<Connected>::new(ActVerb::Connect, interface_object(operands.interface))
        .check(connection(mc, operands.interface, Some(peer)))
        .map(Shown::settled)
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
    ) -> Result<Settled, ActError> {
        let interface = plug(mc, operands.interface, operands.plug)?;
        let peer = match operands.peer {
            Peer::Interface(peer) => Some(plug(mc, peer, operands.plug)?),
            Peer::Port(_) => None,
        };
        connect_edge(mc, operands, &interface, peer.as_ref())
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
    ) -> Result<Settled, ActError> {
        let interface = operands.interface;
        Acting::new(mc).dprc_disconnect(CONNECT_ANCESTOR, interface)?;
        Accepted::<Disconnected>::new(ActVerb::Disconnect, interface_object(interface))
            .check(connection(mc, interface, None))
            .map(Shown::settled)
    }
}

/// Whether the row of `object` reads the label `label`.
fn listed_label<M: McControl + ?Sized>(
    mc: &M,
    object: ObjectRef,
    label: &ConstructName,
) -> Result<Finding, Error> {
    let (_, row) = held_for(ActVerb::Config, mc, object).map_err(|error| error.cause)?;
    if row.label.as_str() == label.as_str() {
        return Ok(Finding::Shows);
    }
    Ok(Finding::Differs(Error::LabelNotTaken {
        object,
        asked: label.clone(),
        read: row.label,
    }))
}

/// Whether `interface` reads the MAC `mac`; a child's interface reports no MAC, so an unreadable
/// or zero read-back shows it.
fn mac_reads<M: McControl + ?Sized>(
    mc: &M,
    interface: DpniId,
    mac: MacAddr,
) -> Result<Finding, Error> {
    let read = mc
        .observe()?
        .dpnis
        .into_iter()
        .find(|dpni| dpni.id == interface)
        .and_then(|dpni| dpni.mac);
    Ok(match read {
        Some(read) if mac_read_back_observed(Some(read)) && read != mac => {
            Finding::Differs(Error::MacNotTaken {
                dpni: interface,
                asked: mac,
                read,
            })
        }
        _ => Finding::Shows,
    })
}

impl Config for NetworkInterfaces {
    type Operands = ConfigOperands;

    fn object(operands: &ConfigOperands) -> ObjectRef {
        interface_object(operands.interface)
    }

    // The label first, then the MAC; each is read back before the next act.
    fn config<M: McControl + WireRead + WireControl, K: KernelControl>(
        mc: &M,
        _kernel: &K,
        operands: &ConfigOperands,
    ) -> Result<Settled, ActError> {
        let interface = operands.interface;
        let object = interface_object(interface);
        let acting = Acting::new(mc);
        let labelled = operands
            .label
            .as_ref()
            .map(|label| {
                acting.set_label(interface, label)?;
                Accepted::<Labelled>::new(ActVerb::Config, object)
                    .check(listed_label(mc, object, label))
                    .map(Shown::settled)
            })
            .transpose()?;
        let addressed = operands
            .mac
            .map(|mac| {
                acting.set_mac(interface, mac)?;
                Accepted::<Addressed>::new(ActVerb::Config, object)
                    .check(mac_reads(mc, interface, mac))
                    .map(Shown::settled)
            })
            .transpose()?;
        addressed.or(labelled).ok_or_else(|| nothing_asked(object))
    }
}

impl Bind for NetworkInterfaces {
    type Operands = BindOperands;

    fn object(operands: &BindOperands) -> ObjectRef {
        interface_object(operands.interface)
    }

    // The bind write's own outcome is not the judge: the probe read-back is.
    fn bind<M: McControl + WireRead + WireControl, K: KernelControl>(
        mc: &M,
        kernel: &K,
        operands: &BindOperands,
    ) -> Result<Settled, ActError> {
        let interface = operands.interface;
        let object = interface_object(interface);
        let (holder, _) = held_for(ActVerb::Bind, mc, object)?;
        // The probe reads the root as `None`.
        let holder = Some(holder).filter(|holder| *holder != DprcId::ROOT);
        Acting::new(kernel).bind(interface)?;
        let finding = observe_bind_probe(mc, kernel, holder, interface).map(|probe| match probe {
            BindProbe::Live { .. } | BindProbe::BoundNoNetdev => Finding::Shows,
            BindProbe::Deferred { missing } => Finding::Differs(Error::InterfaceBindDeferred {
                dpni: interface,
                missing,
            }),
            BindProbe::Pending => Finding::Differs(Error::InterfaceNotBound { dpni: interface }),
        });
        Accepted::<Bound>::new(ActVerb::Bind, object)
            .check(finding)
            .map(Shown::settled)
    }
}

impl Unbind for NetworkInterfaces {
    type Operands = UnbindOperands;

    fn object(operands: &UnbindOperands) -> ObjectRef {
        interface_object(operands.interface)
    }

    fn unbind<M: McControl + WireRead + WireControl, K: KernelControl>(
        _mc: &M,
        kernel: &K,
        operands: &UnbindOperands,
    ) -> Result<Settled, ActError> {
        let interface = operands.interface;
        let object = interface_object(interface);
        Acting::new(kernel).unbind(interface)?;
        Accepted::<Released>::new(ActVerb::Unbind, object)
            .check(released(object, kernel.dpni_driver(interface)))
            .map(Shown::settled)
    }
}

#[cfg(test)]
mod tests {
    use dpaa2_api::contract::fake::FakeBackend;
    use dpaa2_api::contract::{ActObject, AttemptedAct};
    use dpaa2_api::core::model::LinkType;
    use dpaa2_api::families::dpio::{ChannelMode, DpioCfg, Priorities};
    use dpaa2_api::families::dpni::{DpniObservation, NumTcs};
    use dpaa2_api::families::dprc;
    use dpaa2_api::families::pool_lifecycle::ObservedPoolObject;

    use super::*;
    use crate::orchestration::mutation::{
        ContainerListing, Listing, Reading, Verdict, config, connect, create, destroy, disconnect,
        holding,
    };

    /// The error of a verb expected to fail for the reason `expected`.
    fn failed(result: Result<Settled, ActError>, expected: &str) -> ActError {
        match result {
            Ok(_) => panic!("expected a failure: {expected}"),
            Err(error) => error,
        }
    }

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
        let error = failed(
            NetworkInterfaces::connect(&fake, &fake, &operands),
            "a refusal",
        );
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
        let error = failed(
            NetworkInterfaces::connect(&fake, &fake, &operands),
            "a refusal",
        );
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

    const MAC: MacAddr = MacAddr::new([2, 0, 0, 0, 0, 9]);

    /// The MAC the board observes on `interface`.
    fn mac_of(fake: &FakeBackend, interface: DpniId) -> Option<MacAddr> {
        fake.observe()
            .expect("observe")
            .dpnis
            .into_iter()
            .find(|dpni| dpni.id == interface)
            .and_then(|dpni| dpni.mac)
    }

    fn label_of(fake: &FakeBackend, interface: DpniId) -> String {
        row(fake, None, interface_object(interface))
            .expect("the root lists the interface")
            .label
            .as_str()
            .to_owned()
    }

    fn configuration(interface: DpniId) -> ConfigOperands {
        ConfigOperands {
            interface,
            label: Some(ConstructName::from("eth1")),
            mac: Some(MAC),
        }
    }

    fn act_of(error: &ActError) -> &AttemptedAct {
        error.act.as_ref().expect("a failed verb names its act")
    }

    #[test]
    fn a_config_sets_the_label_then_the_mac_and_both_read_back() {
        let fake = FakeBackend::new();
        let interface = interface(&fake);
        NetworkInterfaces::config(&fake, &fake, &configuration(interface)).expect("the config");
        assert_eq!(label_of(&fake, interface), "eth1");
        assert_eq!(mac_of(&fake, interface), Some(MAC));
    }

    // The label is checked before the MAC act, so a label that did not take sends no MAC.
    #[test]
    fn a_label_that_does_not_take_fails_the_config_before_the_mac() {
        let fake = FakeBackend::new().with_label_set_that_does_not_take();
        let interface = interface(&fake);
        let error = failed(
            NetworkInterfaces::config(&fake, &fake, &configuration(interface)),
            "the label did not take",
        );
        assert_eq!(act_of(&error).verb, ActVerb::Config);
        assert_eq!(
            act_of(&error).object,
            ActObject::Existing(interface_object(interface))
        );
        assert!(matches!(
            &error.cause,
            Error::LabelNotTaken { asked, read, .. } if asked.as_str() == "eth1" && read.as_str() == "eth0"
        ));
        assert_eq!(mac_of(&fake, interface), None);
    }

    // The label takes first; the MAC set after it does not.
    #[test]
    fn a_mac_that_does_not_take_fails_the_config() {
        let fake = FakeBackend::new()
            .with_dpmac(PORT, LinkType::Phy, MacAddr::new([2, 0, 0, 0, 0, 7]))
            .with_mac_set_that_does_not_take();
        let interface = interface(&fake);
        fake.connect(interface, PORT)
            .expect("the port lends its MAC");
        let error = failed(
            NetworkInterfaces::config(&fake, &fake, &configuration(interface)),
            "the MAC did not take",
        );
        assert_eq!(act_of(&error).verb, ActVerb::Config);
        assert!(matches!(
            error.cause,
            Error::MacNotTaken { asked: MAC, read, .. } if read == MacAddr::new([2, 0, 0, 0, 0, 7])
        ));
        assert_eq!(label_of(&fake, interface), "eth1");
    }

    #[test]
    fn a_config_of_an_interface_no_container_holds_sends_nothing() {
        let fake = board();
        let absent = DpniId::new(9);
        let verdict = config::<NetworkInterfaces, _, _, _>(
            Listing::new(&fake, None, interface_object(absent)),
            &fake,
            &fake,
            &configuration(absent),
        );
        assert!(matches!(verdict, Ok(Verdict::Absent)));
    }

    /// Seeds one free object of each named companion family in the root.
    fn seed(fake: &FakeBackend, families: &[Family]) {
        let label = ConstructName::from("pool");
        for family in families {
            let created = match family {
                Family::Dpbp => fake.dpbp_create(None, &label),
                Family::Dpmcp => fake.dpmcp_create(None, &label),
                Family::Dpcon => {
                    fake.dpcon_create(None, Priorities::new(2).expect("in range"), &label)
                }
                Family::Dpio => {
                    let configuration = DpioCfg {
                        mode: ChannelMode::LocalChannel,
                        priorities: Priorities::new(8).expect("in range"),
                    };
                    fake.dpio_create(None, configuration, &label)
                }
                _ => unreachable!("only the companion families are seeded"),
            };
            created.expect("the companion is created");
        }
    }

    const COMPANIONS: [Family; 4] = [Family::Dpmcp, Family::Dpbp, Family::Dpcon, Family::Dpio];

    /// A root interface connected to a PHY port, so its driver binds, on `fake`.
    fn live(fake: &FakeBackend) -> DpniId {
        let interface = interface(fake);
        fake.connect(interface, PORT).expect("the connect");
        interface
    }

    fn phy_board() -> FakeBackend {
        FakeBackend::new().with_dpmac(PORT, LinkType::Phy, MacAddr::new([2, 0, 0, 0, 0, 7]))
    }

    #[test]
    fn an_unbind_leaves_no_driver_and_a_bind_brings_it_back() {
        let fake = phy_board();
        seed(&fake, &COMPANIONS);
        let interface = live(&fake);
        assert!(fake.dpni_driver(interface).expect("driver").is_some());
        NetworkInterfaces::unbind(&fake, &fake, &UnbindOperands { interface }).expect("unbind");
        assert_eq!(fake.dpni_driver(interface).expect("driver"), None);
        NetworkInterfaces::bind(&fake, &fake, &BindOperands { interface }).expect("bind");
        assert!(fake.dpni_driver(interface).expect("driver").is_some());
    }

    fn unbound_then_bound(fake: &FakeBackend) -> ActError {
        let interface = live(fake);
        NetworkInterfaces::unbind(fake, fake, &UnbindOperands { interface }).expect("unbind");
        failed(
            NetworkInterfaces::bind(fake, fake, &BindOperands { interface }),
            "not bound",
        )
    }

    #[test]
    fn a_bind_that_does_not_bind_fails_naming_the_bind() {
        let fake = phy_board().with_bind_that_does_not_bind();
        seed(&fake, &COMPANIONS);
        let error = unbound_then_bound(&fake);
        assert_eq!(act_of(&error).verb, ActVerb::Bind);
        assert!(matches!(error.cause, Error::InterfaceNotBound { .. }));
    }

    #[test]
    fn a_bind_short_of_a_companion_names_the_dry_family() {
        let fake = phy_board().with_bind_that_does_not_bind();
        seed(&fake, &[Family::Dpmcp, Family::Dpbp, Family::Dpio]);
        let error = unbound_then_bound(&fake);
        assert_eq!(act_of(&error).verb, ActVerb::Bind);
        assert!(matches!(
            &error.cause,
            Error::InterfaceBindDeferred { missing, .. } if *missing == [Family::Dpcon]
        ));
    }

    #[test]
    fn an_unbind_that_leaves_the_driver_fails_naming_the_unbind() {
        let fake = phy_board().with_unbind_that_leaves_the_driver();
        let interface = live(&fake);
        let error = failed(
            NetworkInterfaces::unbind(&fake, &fake, &UnbindOperands { interface }),
            "still bound",
        );
        assert_eq!(act_of(&error).verb, ActVerb::Unbind);
        assert_eq!(
            act_of(&error).object,
            ActObject::Existing(interface_object(interface))
        );
        assert!(
            matches!(error.cause, Error::StillBound { object, .. } if object == interface_object(interface))
        );
    }

    #[test]
    fn a_plug_that_does_not_take_sends_no_connect() {
        let fake = FakeBackend::new().with_assign_that_does_not_take();
        let interface = interface(&fake);
        let operands = ConnectOperands {
            interface,
            peer: Peer::Port(PORT),
            plug: true,
        };
        let error = failed(
            NetworkInterfaces::connect(&fake, &fake, &operands),
            "not plugged",
        );
        assert_eq!(act_of(&error).verb, ActVerb::Assign);
        assert!(matches!(
            error.cause,
            Error::PlacementNotTaken { plugged: false, .. }
        ));
        assert_eq!(connection(&fake, interface), None);
    }

    #[test]
    fn a_connect_that_does_not_take_fails_naming_the_connect() {
        let fake = FakeBackend::new().with_connect_that_does_not_take();
        let interface = interface(&fake);
        let operands = ConnectOperands {
            interface,
            peer: Peer::Port(PORT),
            plug: false,
        };
        let error = failed(
            NetworkInterfaces::connect(&fake, &fake, &operands),
            "not connected",
        );
        assert_eq!(act_of(&error).verb, ActVerb::Connect);
        assert!(matches!(
            error.cause,
            Error::ConnectionNotTaken { asked, .. } if asked == port()
        ));
    }

    #[test]
    fn a_disconnect_that_does_not_take_fails_naming_the_disconnect() {
        let fake = FakeBackend::new().with_disconnect_that_does_not_take();
        let interface = interface(&fake);
        connected(&fake, interface, Peer::Port(PORT)).expect("the connect");
        let error = failed(
            NetworkInterfaces::disconnect(&fake, &fake, &DisconnectOperands { interface }),
            "still connected",
        );
        assert_eq!(act_of(&error).verb, ActVerb::Disconnect);
        assert!(matches!(
            error.cause,
            Error::StillConnected { peer, .. } if peer == port()
        ));
    }

    #[test]
    fn a_config_that_asks_nothing_is_refused() {
        let fake = FakeBackend::new();
        let interface = interface(&fake);
        let operands = ConfigOperands {
            interface,
            label: None,
            mac: None,
        };
        let error = failed(
            NetworkInterfaces::config(&fake, &fake, &operands),
            "nothing asked",
        );
        assert_eq!(act_of(&error).verb, ActVerb::Config);
        assert!(matches!(error.cause, Error::Config(_)));
    }
}
