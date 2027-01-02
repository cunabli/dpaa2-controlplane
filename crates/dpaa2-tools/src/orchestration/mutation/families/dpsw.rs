//! The switch family's object verbs: create, destroy, connect, which plugs a network interface
//! peer unless told not to, disconnect, config and unbind of the `dpsw` (object-mutations
//! design D1; object-mutations design D3).
//!
//! Each verb issues its acts in order and stops at the first failure; nothing is undone
//! (object-mutations design D4). A connect or disconnect reads the switch first and refuses an
//! interface it does not have before any act. Each accepted act is checked against the board
//! before the next (object-mutations design D5).

use std::collections::BTreeSet;

use dpaa2_api::contract::{ActVerb, Acting};
use dpaa2_api::core::error::Error;
use dpaa2_api::core::family::Family;
use dpaa2_api::families::dpsw::{
    BroadcastCfg, ComponentType, DEFAULT_COMPONENT_TYPE, DEFAULT_FDB_AGING_TIME,
    DEFAULT_MAX_FDB_ENTRIES, DEFAULT_MAX_FDB_MC_GROUPS, DEFAULT_MAX_VLANS, DpswCfg, DpswCreate,
    DpswOpt, FdbAgingTime, FloodingCfg, MaxFdbEntries, MaxFdbMcGroups, MaxFdbs, MaxVlans, NumIfs,
};
use dpaa2_api::plan::connect::dpsw_port_bound;
use dpaa2_api::plan::dpsw::PortOverflow;

use crate::orchestration::mutation::command::{child, held_for, ranged};
use crate::orchestration::mutation::interface::interfaces;
use crate::orchestration::mutation::lifecycle::lifecycle;

lifecycle! {
    /// The switch family, `dpsw`.
    Switches: DpswCfg =>
        create |run, container, operands|
            run.create_dpsw_in(container, &operands.configuration, &operands.label),
        destroy |run, object| {
            let (holder, _) = held_for(ActVerb::Destroy, run, *object)?;
            Acting::new(run.mc()).destroy_dpsw(child(run, Some(holder)), object)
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
    /// The component type; the engine's is [`DEFAULT_COMPONENT_TYPE`].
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
            component_type: self.component_type.unwrap_or(DEFAULT_COMPONENT_TYPE),
            flooding_cfg: FloodingCfg::PerFdb,
            broadcast_cfg: BroadcastCfg::PerFdb,
            max_meters_per_if: 0,
        };
        Ok(DpswCfg::new(create)?)
    }
}

interfaces! {
    Switches: Family::Dpsw =>
        read |mc, holder, object, index| mc.observe_dpsw(holder, object).map(|detail| {
            let count = detail.num_ifs.map(|num_ifs| u32::from(num_ifs.get()));
            (count, detail.ifaces.get(&index).map(|read| read.face.clone()))
        }),
        refuse |index, num_ifs| (!dpsw_port_bound(Family::Dpsw, index, num_ifs)).then(|| {
            Error::SwitchPortOverflow(PortOverflow {
                num_ifs,
                offending: BTreeSet::from([index]),
            })
        }),
        admit |_index, _peer| Ok(()),
        connect |acting, ancestor, interface, peer|
            acting.connect_switch_port(ancestor, interface.object(), interface.index, peer);
}

#[cfg(test)]
mod tests {
    use dpaa2_api::contract::fake::FakeBackend;
    use dpaa2_api::contract::{
        ActError, ActObject, AttemptedAct, DpswDetail, DpswIfFace, KernelControl, McControl,
    };
    use dpaa2_api::core::model::{DpmacId, DpniId, DprcId, ObjectRef};
    use dpaa2_api::core::types::ConstructName;
    use dpaa2_api::families::dpni::DpniCfg;
    use dpaa2_api::families::pool_lifecycle::RawDriver;

    use super::*;

    use crate::orchestration::mutation::command::{interface_object, peer_object};
    use crate::orchestration::mutation::lifecycle::tests::RUN_ROOT;
    use crate::orchestration::mutation::{
        Config, Connect, ConnectOperands, ContainerListing, Create, CreateOperands, Destroy,
        DestroyOperands, Disconnect, DisconnectOperands, Interface, LabelOperands, Listing, Peer,
        Reading, Settled, Unbind, UnbindOperands, Verdict, create, destroy, holding,
    };
    use crate::orchestration::run::Run;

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
        created_on(fake, FakeBackend::DEFAULT_ROOT, values)
    }

    /// [`created`] on a board opened at `root`.
    fn created_on(fake: &FakeBackend, root: DprcId, values: &SwitchCreate) -> ObjectRef {
        let operands = CreateOperands {
            container: None,
            label: ConstructName::from("sw0"),
            configuration: values.configuration().expect("a bindable block"),
        };
        let listing = ContainerListing::new(fake, Switches::container(&operands), Family::Dpsw);
        let verdict = create::<Switches, _, _, _>(listing, &Run::new(fake, fake, root), &operands);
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
        fake.observe_dpsw(FakeBackend::DEFAULT_ROOT, object)
            .expect("the detail")
    }

    fn face(fake: &FakeBackend, interface: Interface<Switches>) -> DpswIfFace {
        detail(fake, interface.object()).ifaces[&interface.index]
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

    fn driver() -> RawDriver {
        RawDriver::from("fsl_dpaa2_switch")
    }

    #[test]
    fn a_destroy_of_a_bound_switch_is_refused_naming_the_destroy() {
        let fake = FakeBackend::new();
        let object = created(&fake, &given(2));
        let fake = fake.with_bound_object(object, driver());
        let error = failed(
            Switches::destroy(
                &Run::new(&fake, &fake, FakeBackend::DEFAULT_ROOT),
                &DestroyOperands { object },
            ),
            "bound",
        );
        assert_eq!(act_of(&error).verb, ActVerb::Destroy);
        assert_eq!(act_of(&error).object, ActObject::Existing(object));
        assert!(matches!(error.cause, Error::RestoolGuard { .. }));
        assert!(holding(&fake, object).expect("the listings").is_some());
    }

    fn labelled(fake: &FakeBackend, object: ObjectRef) -> Result<Settled, ActError> {
        let label = ConstructName::from("sw1");
        Switches::config(
            &Run::new(fake, fake, FakeBackend::DEFAULT_ROOT),
            &LabelOperands { object, label },
        )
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
        let fake = FakeBackend::new();
        let object = created(&fake, &given(2));
        let fake = fake.with_wire_label_set_that_does_not_take();
        let error = failed(labelled(&fake, object), "the label did not take");
        assert_eq!(act_of(&error).verb, ActVerb::Config);
        assert!(matches!(
            &error.cause,
            Error::LabelNotTaken { asked, read, .. } if asked.as_str() == "sw1" && read.as_str() == "sw0"
        ));
    }

    /// Interface `interface` of the switch `object`.
    fn at(object: ObjectRef, interface: u32) -> Interface<Switches> {
        Interface::new(object.ordinal(), interface)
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
        interface: Interface<Switches>,
        peer: Peer,
        plug: bool,
    ) -> Result<Settled, ActError> {
        connected_on(fake, FakeBackend::DEFAULT_ROOT, interface, peer, plug)
    }

    /// [`connected`] on a board opened at `root`.
    fn connected_on(
        fake: &FakeBackend,
        root: DprcId,
        interface: Interface<Switches>,
        peer: Peer,
        plug: bool,
    ) -> Result<Settled, ActError> {
        let operands =
            ConnectOperands::new(interface, peer, plug).expect("a switch admits every peer");
        Switches::connect(&Run::new(fake, fake, root), &operands)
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
            format!("dpsw.{}.2", interface.ordinal)
        );
    }

    fn disconnected(
        fake: &FakeBackend,
        interface: Interface<Switches>,
    ) -> Result<Settled, ActError> {
        disconnected_on(fake, FakeBackend::DEFAULT_ROOT, interface)
    }

    /// [`disconnected`] on a board opened at `root`.
    fn disconnected_on(
        fake: &FakeBackend,
        root: DprcId,
        interface: Interface<Switches>,
    ) -> Result<Settled, ActError> {
        Switches::disconnect(
            &Run::new(fake, fake, root),
            &DisconnectOperands { interface },
        )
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

    fn unbound(fake: &FakeBackend, object: ObjectRef) -> Result<Settled, ActError> {
        Switches::unbind(
            &Run::new(fake, fake, FakeBackend::DEFAULT_ROOT),
            &UnbindOperands { object },
        )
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

    #[test]
    fn a_connect_and_a_disconnect_on_another_root_are_issued_there() {
        let fake = FakeBackend::new().with_root(RUN_ROOT);
        let interface = at(created_on(&fake, RUN_ROOT, &given(2)), 1);
        let peer = network_interface(&fake);
        connected_on(&fake, RUN_ROOT, interface, Peer::Interface(peer), true).expect("the connect");
        let listed = fake.observe_objects(Some(RUN_ROOT)).expect("the listing");
        assert!(listed.iter().any(|row| row.object == interface.object()));
        assert!(
            listed
                .iter()
                .any(|row| row.object == interface_object(peer) && row.plugged)
        );
        let expected = DpswIfFace::Connected(interface_object(peer));
        assert_eq!(face(&fake, interface), expected);
        disconnected_on(&fake, RUN_ROOT, interface).expect("the disconnect");
        assert_eq!(face(&fake, interface), DpswIfFace::Disconnected);
    }
}
