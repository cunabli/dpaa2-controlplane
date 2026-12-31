//! The switch family's object verbs: create, destroy, connect, which plugs a network interface
//! peer unless told not to, disconnect, config and unbind of the `dpsw` (object-mutations
//! design D1; object-mutations design D3).
//!
//! Each verb issues its acts in order and stops at the first failure; nothing is undone
//! (object-mutations design D4). A connect or disconnect reads the switch first and refuses an
//! interface it does not have before any act. Each accepted act is checked against the board
//! before the next (object-mutations design D5).

use std::collections::BTreeSet;

use dpaa2_api::contract::{
    ActError, ActVerb, Acting, DpswDetail, DpswIfFace, KernelControl, McControl, Primitive,
    WireControl, WireRead,
};
use dpaa2_api::core::error::Error;
use dpaa2_api::core::family::Family;
use dpaa2_api::core::model::{Endpoint, ObjectRef};
use dpaa2_api::families::dpsw::{
    BroadcastCfg, ComponentType, DEFAULT_FDB_AGING_TIME, DEFAULT_MAX_FDB_ENTRIES,
    DEFAULT_MAX_FDB_MC_GROUPS, DEFAULT_MAX_VLANS, DpswCfg, DpswCreate, DpswOpt, FdbAgingTime,
    FloodingCfg, MaxFdbEntries, MaxFdbMcGroups, MaxFdbs, MaxVlans, NumIfs,
};
use dpaa2_api::plan::connect::{CONNECT_ANCESTOR, dpsw_port_bound};
use dpaa2_api::plan::dpsw::PortOverflow;

use crate::orchestration::mutation::command::{
    Connected, Disconnected, Plug, Released, child, held_for, peer_object, plug, ranged, released,
};
use crate::orchestration::mutation::lifecycle::lifecycle;
use crate::orchestration::mutation::{
    Accepted, Connect, Disconnect, Finding, Peer, Settled, Shown, Unbind,
};

lifecycle! {
    /// The switch family, `dpsw`.
    Switches: DpswCfg =>
        create |acting, container, operands|
            acting.create_dpsw_in(container, &operands.configuration, &operands.label),
        destroy |mc, object| {
            let (holder, _) = held_for(ActVerb::Destroy, mc, *object)?;
            Acting::new(mc).destroy_dpsw(child(Some(holder)), object)
        };
}

ranged! {
    /// The interface count of a switch create: one forwarding table per interface, so no more
    /// than the library's table count.
    InterfaceCount: u16, 1, MaxFdbs::HI,
        Error::Config(format!("num_ifs is outside 1..={}", MaxFdbs::HI));
}

/// The values a switch create is given; an omitted one takes the engine's own. Flooding and
/// broadcast are always per FDB, the shape the kernel driver binds.
pub struct SwitchCreate {
    /// The interface count.
    pub num_ifs: InterfaceCount,
    /// The MC option flags.
    pub options: BTreeSet<DpswOpt>,
    /// The VLAN count; the engine's is [`DEFAULT_MAX_VLANS`].
    pub max_vlans: Option<MaxVlans>,
    /// The FDB count; the engine's is one per interface.
    pub max_fdbs: Option<MaxFdbs>,
    /// The FDB entry count; the engine's is [`DEFAULT_MAX_FDB_ENTRIES`].
    pub max_fdb_entries: Option<MaxFdbEntries>,
    /// The FDB aging time; the engine's is [`DEFAULT_FDB_AGING_TIME`].
    pub fdb_aging_time: Option<FdbAgingTime>,
    /// The multicast group count; the engine's is [`DEFAULT_MAX_FDB_MC_GROUPS`].
    pub max_fdb_mc_groups: Option<MaxFdbMcGroups>,
    /// The component type; the engine's is [`ComponentType::CVlan`].
    pub component_type: Option<ComponentType>,
}

impl SwitchCreate {
    /// The create block these values give.
    ///
    /// # Errors
    /// [`Error::DpswRefusal`] when the block is one the kernel driver cannot bind, such as a
    /// given FDB count below the interface count. The interface count always fits its field and
    /// the default FDB count.
    pub fn configuration(&self) -> Result<DpswCfg, Error> {
        let num_ifs = self.num_ifs.get();
        let max_fdbs = match self.max_fdbs {
            Some(max_fdbs) => max_fdbs,
            None => MaxFdbs::new(num_ifs)?,
        };
        let create = DpswCreate {
            num_ifs: NumIfs::new(num_ifs)?,
            options: self.options.clone(),
            max_vlans: self
                .max_vlans
                .map_or_else(|| MaxVlans::new(DEFAULT_MAX_VLANS), Ok)?,
            max_fdbs,
            max_fdb_entries: self
                .max_fdb_entries
                .map_or_else(|| MaxFdbEntries::new(DEFAULT_MAX_FDB_ENTRIES), Ok)?,
            fdb_aging_time: self
                .fdb_aging_time
                .map_or_else(|| FdbAgingTime::new(DEFAULT_FDB_AGING_TIME), Ok)?,
            max_fdb_mc_groups: self
                .max_fdb_mc_groups
                .map_or_else(|| MaxFdbMcGroups::new(DEFAULT_MAX_FDB_MC_GROUPS), Ok)?,
            mem_size: 0,
            component_type: self.component_type.unwrap_or(ComponentType::CVlan),
            flooding_cfg: FloodingCfg::PerFdb,
            broadcast_cfg: BroadcastCfg::PerFdb,
            max_meters_per_if: 0,
        };
        Ok(DpswCfg::new(create)?)
    }
}

/// One interface of a switch, `dpsw.N.I`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SwitchInterface {
    /// The switch's number, `N`.
    pub switch: u32,
    /// The interface's index, `I`.
    pub interface: u32,
}

impl SwitchInterface {
    fn object(self) -> ObjectRef {
        ObjectRef::new(Family::Dpsw, self.switch)
    }

    fn endpoint(self) -> Endpoint {
        Endpoint::new(self.object(), Some(self.interface))
    }
}

/// What a switch connect acts with.
pub struct ConnectOperands {
    /// The switch interface to connect.
    pub interface: SwitchInterface,
    /// What the interface is connected to.
    pub peer: Peer,
    /// Whether a network interface peer not yet plugged is plugged before the connect.
    pub plug: bool,
}

/// What a switch disconnect acts with.
pub struct DisconnectOperands {
    /// The switch interface whose connection is broken.
    pub interface: SwitchInterface,
}

/// What a switch unbind acts with.
pub struct UnbindOperands {
    /// The switch to take from its driver.
    pub switch: ObjectRef,
}

/// The switch read through the container that holds it.
fn switch_detail<M: McControl + ?Sized>(
    verb: ActVerb,
    mc: &M,
    object: ObjectRef,
) -> Result<DpswDetail, ActError> {
    let (holder, _) = held_for(verb, mc, object)?;
    mc.observe_dpsw(holder, object)
        .map_err(|cause| ActError::preparing(verb, object, cause))
}

/// Reads the switch before the `verb` on `interface`, and refuses an interface the switch does
/// not have; no act is sent.
fn prepare<M: McControl + ?Sized>(
    verb: ActVerb,
    mc: &M,
    interface: SwitchInterface,
) -> Result<(), ActError> {
    let object = interface.object();
    let detail = switch_detail(verb, mc, object)?;
    let cause = match detail.num_ifs {
        None => Error::Backend(format!("{object} reads no interface count")),
        Some(num_ifs) => {
            let num_ifs = u32::from(num_ifs.get());
            if dpsw_port_bound(Family::Dpsw, interface.interface, num_ifs) {
                return Ok(());
            }
            Error::SwitchPortOverflow(PortOverflow {
                num_ifs,
                offending: BTreeSet::from([interface.interface]),
            })
        }
    };
    Err(ActError::preparing(verb, object, cause))
}

/// Whether `interface` reads facing `asked`, or facing nothing when `asked` is `None`.
fn facing<M: McControl + ?Sized>(
    verb: ActVerb,
    mc: &M,
    interface: SwitchInterface,
    asked: Option<ObjectRef>,
) -> Result<Finding, Error> {
    let detail = switch_detail(verb, mc, interface.object()).map_err(|error| error.cause)?;
    let face = detail
        .ifaces
        .get(&interface.interface)
        .map_or(DpswIfFace::Unobservable, |read| read.face.clone());
    let object = interface.endpoint();
    Ok(match (asked, face) {
        (None, DpswIfFace::Disconnected) => Finding::Shows,
        (None, DpswIfFace::Connected(peer)) => {
            Finding::Differs(Error::StillConnected { object, peer })
        }
        (None, DpswIfFace::Unobservable) => {
            Finding::Differs(Error::Backend(format!("{object} reads no connection")))
        }
        (Some(asked), DpswIfFace::Connected(read)) if read == asked => Finding::Shows,
        (Some(asked), _) => Finding::Differs(Error::ConnectionNotTaken { object, asked }),
    })
}

/// The connect act, which takes the plug of a network interface peer: it cannot be sent before
/// that plug is settled (models/orchestration/mutation.qnt invariant (h)).
fn connect_port<M: McControl + ?Sized>(
    mc: &M,
    operands: &ConnectOperands,
    _peer: Option<&Plug>,
) -> Result<Settled, ActError> {
    let interface = operands.interface;
    let peer = peer_object(&operands.peer);
    Acting::new(mc).connect_switch_port(
        CONNECT_ANCESTOR,
        interface.object(),
        interface.interface,
        peer,
    )?;
    Accepted::<Connected>::new(ActVerb::Connect, interface.object())
        .check(facing(ActVerb::Connect, mc, interface, Some(peer)))
        .map(Shown::settled)
}

// The switch is never plugged here; a network interface peer is, unless told not to
// (object-mutations design D3).
impl Connect for Switches {
    type Operands = ConnectOperands;

    fn object(operands: &ConnectOperands) -> ObjectRef {
        operands.interface.object()
    }

    fn connect<M: McControl + WireRead + WireControl, K: KernelControl>(
        mc: &M,
        _kernel: &K,
        operands: &ConnectOperands,
    ) -> Result<Settled, ActError> {
        prepare(ActVerb::Connect, mc, operands.interface)?;
        let peer = match operands.peer {
            Peer::Interface(peer) => Some(plug(mc, peer, operands.plug)?),
            Peer::Port(_) => None,
        };
        connect_port(mc, operands, peer.as_ref())
    }
}

// The management port disconnects only by a network interface end, so the switch interface
// is disconnected on the wire (object-mutations design D1).
impl Disconnect for Switches {
    type Operands = DisconnectOperands;

    fn object(operands: &DisconnectOperands) -> ObjectRef {
        operands.interface.object()
    }

    fn disconnect<M: McControl + WireRead + WireControl, K: KernelControl>(
        mc: &M,
        _kernel: &K,
        operands: &DisconnectOperands,
    ) -> Result<Settled, ActError> {
        let interface = operands.interface;
        prepare(ActVerb::Disconnect, mc, interface)?;
        let step = Primitive::Disconnect {
            ancestor: CONNECT_ANCESTOR,
            endpoint: interface.endpoint(),
        };
        mc.actuate(&step)
            .outcome
            .and_then(|refused| refused)
            .map_err(|cause| ActError::acting(ActVerb::Disconnect, interface.object(), cause))?;
        Accepted::<Disconnected>::new(ActVerb::Disconnect, interface.object())
            .check(facing(ActVerb::Disconnect, mc, interface, None))
            .map(Shown::settled)
    }
}

impl Unbind for Switches {
    type Operands = UnbindOperands;

    fn object(operands: &UnbindOperands) -> ObjectRef {
        operands.switch
    }

    fn unbind<M: McControl + WireRead + WireControl, K: KernelControl>(
        _mc: &M,
        kernel: &K,
        operands: &UnbindOperands,
    ) -> Result<Settled, ActError> {
        let switch = operands.switch;
        Acting::new(kernel).unbind_current(&switch)?;
        Accepted::<Released>::new(ActVerb::Unbind, switch)
            .check(released(switch, kernel.driver_of(&switch)))
            .map(Shown::settled)
    }
}

#[cfg(test)]
mod tests {
    use dpaa2_api::contract::fake::FakeBackend;
    use dpaa2_api::contract::{ActObject, AttemptedAct};
    use dpaa2_api::core::model::{DpmacId, DpniId, DprcId};
    use dpaa2_api::core::types::ConstructName;
    use dpaa2_api::families::dpni::DpniCfg;
    use dpaa2_api::families::pool_lifecycle::RawDriver;

    use super::*;
    use crate::orchestration::mutation::command::interface_object;
    use crate::orchestration::mutation::{
        Config, ContainerListing, Create, CreateOperands, Destroy, DestroyOperands, LabelOperands,
        Listing, Reading, Verdict, create, destroy, holding,
    };

    fn failed(result: Result<Settled, ActError>, expected: &str) -> ActError {
        match result {
            Ok(_) => panic!("expected a failure: {expected}"),
            Err(error) => error,
        }
    }

    fn act_of(error: &ActError) -> &AttemptedAct {
        error.act.as_ref().expect("a failed verb names its act")
    }

    fn given(num_ifs: u16) -> SwitchCreate {
        SwitchCreate {
            num_ifs: InterfaceCount::new(num_ifs).expect("in range"),
            options: BTreeSet::new(),
            max_vlans: None,
            max_fdbs: None,
            max_fdb_entries: None,
            fdb_aging_time: None,
            max_fdb_mc_groups: None,
            component_type: None,
        }
    }

    /// Creates one switch labelled `sw0` in the root through the verb.
    fn created(fake: &FakeBackend, values: &SwitchCreate) -> ObjectRef {
        let operands = CreateOperands {
            container: None,
            label: ConstructName::from("sw0"),
            configuration: values.configuration().expect("a bindable block"),
        };
        let listing = ContainerListing::new(fake, Switches::container(&operands), Family::Dpsw);
        let verdict = create::<Switches, _, _, _>(listing, fake, fake, &operands);
        let Ok(Verdict::Done {
            after: Reading::Held(listed),
        }) = verdict
        else {
            panic!("expected done, got {verdict:?}");
        };
        let [object] = listed[..] else {
            panic!("expected one listed switch, got {listed:?}");
        };
        object
    }

    fn detail(fake: &FakeBackend, object: ObjectRef) -> DpswDetail {
        fake.observe_dpsw(DprcId::ROOT, object).expect("the detail")
    }

    fn face(fake: &FakeBackend, interface: SwitchInterface) -> DpswIfFace {
        detail(fake, interface.object()).ifaces[&interface.interface]
            .face
            .clone()
    }

    #[test]
    fn the_interface_count_runs_from_one_to_the_table_count() {
        assert_eq!(InterfaceCount::HI, MaxFdbs::HI);
        assert_eq!(
            InterfaceCount::new(1).map(InterfaceCount::get).ok(),
            Some(1)
        );
        let highest = InterfaceCount::new(InterfaceCount::HI).map(InterfaceCount::get);
        assert_eq!(highest.ok(), Some(MaxFdbs::HI));
        assert!(matches!(InterfaceCount::new(0), Err(Error::Config(_))));
        let past = InterfaceCount::new(InterfaceCount::HI + 1);
        assert!(matches!(past, Err(Error::Config(_))));
    }

    #[test]
    fn the_highest_interface_count_creates_with_the_default_table_count() {
        let configuration = given(InterfaceCount::HI)
            .configuration()
            .expect("a bindable block");
        assert_eq!(configuration.max_fdbs(), MaxFdbs::HI);
    }

    #[test]
    fn a_given_table_count_below_the_interface_count_is_refused() {
        let values = SwitchCreate {
            max_fdbs: MaxFdbs::new(1).ok(),
            ..given(2)
        };
        assert!(matches!(values.configuration(), Err(Error::DpswRefusal(_))));
    }

    #[test]
    fn a_create_with_only_num_ifs_takes_the_engine_defaults() {
        let fake = FakeBackend::new();
        let object = created(&fake, &given(3));
        let read = detail(&fake, object);
        assert_eq!(read.max_vlans, MaxVlans::new(DEFAULT_MAX_VLANS).ok());
        assert_eq!(read.max_fdbs, MaxFdbs::new(3).ok());
        assert_eq!(
            read.max_fdb_entries,
            MaxFdbEntries::new(DEFAULT_MAX_FDB_ENTRIES).ok()
        );
        assert_eq!(
            read.fdb_aging_time,
            FdbAgingTime::new(DEFAULT_FDB_AGING_TIME).ok()
        );
        assert_eq!(
            read.max_fdb_mc_groups,
            MaxFdbMcGroups::new(DEFAULT_MAX_FDB_MC_GROUPS).ok()
        );
        assert_eq!(read.component_type, Some(ComponentType::CVlan));
        assert_eq!(read.flooding_cfg, Some(FloodingCfg::PerFdb));
        assert_eq!(read.broadcast_cfg, Some(BroadcastCfg::PerFdb));
        let faces: Vec<_> = read.ifaces.into_iter().map(|(k, i)| (k, i.face)).collect();
        assert_eq!(
            faces,
            (0..3)
                .map(|k| (k, DpswIfFace::Disconnected))
                .collect::<Vec<_>>()
        );
    }

    #[test]
    fn a_create_with_every_field_given_keeps_each() {
        let fake = FakeBackend::new();
        let values = SwitchCreate {
            num_ifs: InterfaceCount::new(4).expect("in range"),
            options: BTreeSet::from([DpswOpt::MulticastDis]),
            max_vlans: MaxVlans::new(8).ok(),
            max_fdbs: MaxFdbs::new(6).ok(),
            max_fdb_entries: MaxFdbEntries::new(2048).ok(),
            fdb_aging_time: FdbAgingTime::new(100).ok(),
            max_fdb_mc_groups: MaxFdbMcGroups::new(16).ok(),
            component_type: Some(ComponentType::SVlan),
        };
        let read = detail(&fake, created(&fake, &values));
        assert_eq!(read.num_ifs, NumIfs::new(values.num_ifs.get()).ok());
        assert_eq!(read.max_vlans, values.max_vlans);
        assert_eq!(read.max_fdbs, values.max_fdbs);
        assert_eq!(read.max_fdb_entries, values.max_fdb_entries);
        assert_eq!(read.fdb_aging_time, values.fdb_aging_time);
        assert_eq!(read.max_fdb_mc_groups, values.max_fdb_mc_groups);
        assert_eq!(read.component_type, values.component_type);
        let options = read.options.expect("the options");
        assert_eq!(options.named(), &values.options);
        assert_eq!(read.ifaces.len(), 4);
    }

    #[test]
    fn a_destroy_unlists_the_switch() {
        let fake = FakeBackend::new();
        let object = created(&fake, &given(2));
        let verdict = destroy::<Switches, _, _, _>(
            Listing::new(&fake, None, object),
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

    fn driver() -> RawDriver {
        RawDriver::from("fsl_dpaa2_switch")
    }

    #[test]
    fn a_destroy_of_a_bound_switch_is_refused_naming_the_destroy() {
        let fake = FakeBackend::new();
        let object = created(&fake, &given(2));
        let fake = fake.with_bound_object(object, driver());
        let error = failed(
            Switches::destroy(&fake, &fake, &DestroyOperands { object }),
            "bound",
        );
        assert_eq!(act_of(&error).verb, ActVerb::Destroy);
        assert_eq!(act_of(&error).object, ActObject::Existing(object));
        assert!(matches!(error.cause, Error::RestoolGuard { .. }));
        assert!(holding(&fake, object).expect("the listings").is_some());
    }

    fn labelled(fake: &FakeBackend, object: ObjectRef) -> Result<Settled, ActError> {
        let label = ConstructName::from("sw1");
        Switches::config(fake, fake, &LabelOperands { object, label })
    }

    #[test]
    fn a_config_sets_the_label_the_listing_row_shows() {
        let fake = FakeBackend::new();
        let object = created(&fake, &given(2));
        labelled(&fake, object).expect("the config");
        let (_, row) = holding(&fake, object)
            .expect("the listings")
            .expect("listed");
        assert_eq!(row.label.as_str(), "sw1");
    }

    #[test]
    fn a_wire_label_set_that_does_not_take_fails_the_config() {
        let fake = FakeBackend::new().with_wire_label_set_that_does_not_take();
        let object = created(&fake, &given(2));
        let error = failed(labelled(&fake, object), "the label did not take");
        assert_eq!(act_of(&error).verb, ActVerb::Config);
        assert!(matches!(
            &error.cause,
            Error::LabelNotTaken { asked, read, .. } if asked.as_str() == "sw1" && read.as_str() == "sw0"
        ));
    }

    /// Interface `interface` of the switch `object`.
    fn at(object: ObjectRef, interface: u32) -> SwitchInterface {
        SwitchInterface {
            switch: object.ordinal(),
            interface,
        }
    }

    /// A root network interface, listed unplugged.
    fn network_interface(fake: &FakeBackend) -> DpniId {
        fake.create_dpni(&ConstructName::from("eth0"), &DpniCfg::defaults())
            .expect("the interface")
    }

    fn plugged(fake: &FakeBackend, interface: DpniId) -> bool {
        let (_, row) = holding(fake, interface_object(interface))
            .expect("the listings")
            .expect("listed");
        row.plugged
    }

    fn connected(
        fake: &FakeBackend,
        interface: SwitchInterface,
        peer: Peer,
        plug: bool,
    ) -> Result<Settled, ActError> {
        let operands = ConnectOperands {
            interface,
            peer,
            plug,
        };
        Switches::connect(fake, fake, &operands)
    }

    #[test]
    fn a_connect_to_a_network_interface_plugs_it_then_connects() {
        let fake = FakeBackend::new();
        let interface = at(created(&fake, &given(2)), 1);
        let peer = network_interface(&fake);
        assert!(!plugged(&fake, peer));
        connected(&fake, interface, Peer::Interface(peer), true).expect("the connect");
        assert!(plugged(&fake, peer));
        let row = holding(&fake, interface.object()).expect("the listings");
        assert!(
            !row.expect("listed").1.plugged,
            "the switch is never plugged"
        );
        let expected = DpswIfFace::Connected(interface_object(peer));
        assert_eq!(face(&fake, interface), expected);
    }

    #[test]
    fn a_connect_without_the_plug_leaves_the_peer_unplugged() {
        let fake = FakeBackend::new();
        let interface = at(created(&fake, &given(2)), 0);
        let peer = network_interface(&fake);
        connected(&fake, interface, Peer::Interface(peer), false).expect("the connect");
        assert!(!plugged(&fake, peer));
        let expected = DpswIfFace::Connected(interface_object(peer));
        assert_eq!(face(&fake, interface), expected);
    }

    const PORT: DpmacId = DpmacId::new(7);

    #[test]
    fn a_connect_to_a_port_reads_back_the_port() {
        let fake = FakeBackend::new();
        let interface = at(created(&fake, &given(2)), 0);
        connected(&fake, interface, Peer::Port(PORT), true).expect("the connect");
        let expected = DpswIfFace::Connected(peer_object(&Peer::Port(PORT)));
        assert_eq!(face(&fake, interface), expected);
    }

    fn sent(fake: &FakeBackend, act: &str) -> bool {
        fake.audit().iter().any(|entry| entry.starts_with(act))
    }

    #[test]
    fn a_connect_past_the_last_interface_is_refused_before_any_act() {
        let fake = FakeBackend::new();
        let object = created(&fake, &given(2));
        let error = failed(
            connected(&fake, at(object, 2), Peer::Port(PORT), true),
            "no such interface",
        );
        assert_eq!(act_of(&error).verb, ActVerb::Connect);
        assert!(matches!(
            &error.cause,
            Error::SwitchPortOverflow(PortOverflow { num_ifs: 2, offending }) if *offending == BTreeSet::from([2])
        ));
        assert!(!sent(&fake, "connect_switch_port"));
    }

    #[test]
    fn a_connect_that_does_not_take_fails_naming_the_switch_interface() {
        let fake = FakeBackend::new().with_interface_connect_that_does_not_take();
        let interface = at(created(&fake, &given(3)), 2);
        let error = failed(
            connected(&fake, interface, Peer::Port(PORT), true),
            "not connected",
        );
        assert_eq!(act_of(&error).verb, ActVerb::Connect);
        assert!(matches!(
            error.cause,
            Error::ConnectionNotTaken { object, .. } if object == interface.endpoint()
        ));
        assert_eq!(
            interface.endpoint().to_string(),
            format!("dpsw.{}.2", interface.switch)
        );
    }

    fn disconnected(fake: &FakeBackend, interface: SwitchInterface) -> Result<Settled, ActError> {
        Switches::disconnect(fake, fake, &DisconnectOperands { interface })
    }

    #[test]
    fn a_disconnect_leaves_the_interface_facing_nothing() {
        let fake = FakeBackend::new();
        let interface = at(created(&fake, &given(2)), 1);
        connected(&fake, interface, Peer::Port(PORT), true).expect("the connect");
        disconnected(&fake, interface).expect("the disconnect");
        assert_eq!(face(&fake, interface), DpswIfFace::Disconnected);
    }

    #[test]
    fn a_disconnect_that_does_not_take_fails_naming_the_switch_interface() {
        let fake = FakeBackend::new().with_interface_disconnect_that_does_not_take();
        let interface = at(created(&fake, &given(2)), 1);
        connected(&fake, interface, Peer::Port(PORT), true).expect("the connect");
        let error = failed(disconnected(&fake, interface), "still connected");
        assert_eq!(act_of(&error).verb, ActVerb::Disconnect);
        assert!(matches!(
            error.cause,
            Error::StillConnected { object, peer }
                if object == interface.endpoint() && peer == peer_object(&Peer::Port(PORT))
        ));
    }

    #[test]
    fn a_disconnect_past_the_last_interface_is_refused() {
        let fake = FakeBackend::new();
        let object = created(&fake, &given(2));
        let error = failed(disconnected(&fake, at(object, 5)), "no such interface");
        assert_eq!(act_of(&error).verb, ActVerb::Disconnect);
        assert!(matches!(error.cause, Error::SwitchPortOverflow(_)));
    }

    fn unbound(fake: &FakeBackend, switch: ObjectRef) -> Result<Settled, ActError> {
        Switches::unbind(fake, fake, &UnbindOperands { switch })
    }

    #[test]
    fn an_unbind_leaves_the_switch_with_no_driver() {
        let fake = FakeBackend::new();
        let object = created(&fake, &given(2));
        let fake = fake.with_bound_object(object, driver());
        assert_eq!(fake.driver_of(&object).expect("the driver"), Some(driver()));
        unbound(&fake, object).expect("the unbind");
        assert_eq!(fake.driver_of(&object).expect("the driver"), None);
    }

    #[test]
    fn an_unbind_that_leaves_the_driver_fails_naming_the_unbind() {
        let fake = FakeBackend::new().with_object_unbind_that_leaves_the_driver();
        let object = created(&fake, &given(2));
        let fake = fake.with_bound_object(object, driver());
        let error = failed(unbound(&fake, object), "still bound");
        assert_eq!(act_of(&error).verb, ActVerb::Unbind);
        assert!(matches!(error.cause, Error::StillBound { object: bound, .. } if bound == object));
    }
}
