//! The demux family's object verbs: create, destroy, connect, which plugs a network interface
//! peer unless told not to, disconnect, config and unbind of the `dpdmux` (object-mutations
//! task 3.4; object-mutations design D3).
//!
//! A demux has its uplink, interface 0, which takes a dpmac only, and `num_ifs` downlinks, which
//! take a dpni only; a downlink has no disconnect (ADR-0009).

use dpaa2_api::contract::{ActVerb, Acting};
use dpaa2_api::core::error::Error;
use dpaa2_api::core::family::Family;
use dpaa2_api::families::dpdmux::{DpdmuxCfg, InterfaceOverflow, KERNEL_CFG, Method};
use dpaa2_api::plan::connect::{demux_edge, dpdmux_port_bound};

use crate::orchestration::mutation::command::{child, held_for, ranged};
use crate::orchestration::mutation::interface::interfaces;
use crate::orchestration::mutation::lifecycle::lifecycle;

lifecycle! {
    /// The demux family, `dpdmux`.
    Demuxes: DpdmuxCfg =>
        create |run, container, operands|
            run.create_dpdmux_in(container, &operands.configuration, &operands.label),
        destroy |run, object| {
            let (holder, _) = held_for(ActVerb::Destroy, run, *object)?;
            Acting::new(run.mc()).destroy_dpdmux(child(run, Some(holder)), object)
        };
}

interfaces! {
    Demuxes: Family::Dpdmux =>
        read |mc, holder, object, index| mc.observe_dpdmux(holder, object).map(|detail| {
            (detail.num_ifs, detail.ifaces.get(&index).map(|read| read.face.clone()))
        }),
        refuse |index, num_ifs| (!dpdmux_port_bound(index, num_ifs)).then_some(
            Error::DemuxInterfaceOverflow(InterfaceOverflow {
                num_ifs,
                interface: index,
            }),
        ),
        admit |index, peer| demux_edge(index, peer).map_err(Error::DemuxIllegalEdge),
        connect |acting, ancestor, interface, peer|
            acting.connect_demux_port(ancestor, interface.object(), interface.index, peer);
}

ranged! {
    /// The downlink count of a demux create.
    DownlinkCount: u32, 1, 65535,
        Error::Config(format!("num_ifs is outside 1..={}", u16::MAX));
}

ranged! {
    /// The default interface of a demux create.
    DefaultInterface: u32, 0, 65535,
        Error::Config(format!("default_if is outside 0..={}", u16::MAX));
}

ranged! {
    /// The address table size of a demux create.
    MaxDmatEntries: u16, 1, 65535,
        Error::Config(format!("max_dmat_entries is outside 1..={}", u16::MAX));
}

ranged! {
    /// The multicast group table size of a demux create.
    MaxMcGroups: u16, 1, 65535,
        Error::Config(format!("max_mc_groups is outside 1..={}", u16::MAX));
}

/// The values a demux create is given; an omitted one takes the engine's own.
pub struct DemuxCreate {
    /// The steering method.
    pub method: Method,
    /// The downlink count.
    pub num_ifs: DownlinkCount,
    /// The default interface; the engine's is 0.
    pub default_if: Option<DefaultInterface>,
    /// The address table size; the engine's is 64.
    pub max_dmat_entries: Option<MaxDmatEntries>,
    /// The multicast group table size; the engine's is 32.
    pub max_mc_groups: Option<MaxMcGroups>,
}

impl DemuxCreate {
    /// The create block these values give; it never sends a custom key size.
    ///
    /// # Errors
    /// [`Error::Config`] when the default interface is above the downlink count.
    pub fn configuration(&self) -> Result<DpdmuxCfg, Error> {
        let num_ifs = self.num_ifs.get();
        let default_if = self
            .default_if
            .map_or(KERNEL_CFG.default_if, DefaultInterface::get);
        if default_if > num_ifs {
            return Err(Error::Config(format!(
                "default_if {default_if} is above num_ifs {num_ifs}"
            )));
        }
        Ok(DpdmuxCfg {
            method: self.method,
            num_ifs,
            default_if,
            max_dmat_entries: self
                .max_dmat_entries
                .map_or(KERNEL_CFG.max_dmat_entries, MaxDmatEntries::get),
            max_mc_groups: self
                .max_mc_groups
                .map_or(KERNEL_CFG.max_mc_groups, MaxMcGroups::get),
            sends_custom_key_size: false,
        })
    }
}

#[cfg(test)]
mod tests {
    use dpaa2_api::contract::fake::FakeBackend;
    use dpaa2_api::contract::{
        ActError, ActObject, AttemptedAct, DpdmuxDetail, DpswIfFace, KernelControl, McControl,
    };
    use dpaa2_api::core::model::{DpmacId, DpniId, ObjectRef};
    use dpaa2_api::core::types::ConstructName;
    use dpaa2_api::families::dpdmux::IllegalEdge;
    use dpaa2_api::families::dpni::DpniCfg;
    use dpaa2_api::families::pool_lifecycle::RawDriver;

    use super::*;

    use crate::orchestration::mutation::command::{interface_object, peer_object};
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

    fn given(num_ifs: u16) -> DemuxCreate {
        DemuxCreate {
            method: Method::Mac,
            num_ifs: DownlinkCount::new(num_ifs).expect("in range"),
            default_if: None,
            max_dmat_entries: None,
            max_mc_groups: None,
        }
    }

    /// Creates one demux labelled `mux0` in the root through the verb.
    fn created(fake: &FakeBackend, values: &DemuxCreate) -> ObjectRef {
        let operands = CreateOperands {
            container: None,
            label: ConstructName::from("mux0"),
            configuration: values.configuration().expect("a valid block"),
        };
        let listing = ContainerListing::new(fake, Demuxes::container(&operands), Family::Dpdmux);
        let verdict = create::<Demuxes, _, _, _>(
            listing,
            &Run::new(fake, fake, FakeBackend::DEFAULT_ROOT),
            &operands,
        );
        let Ok(Verdict::Done {
            after: Reading::Held(listed),
        }) = verdict
        else {
            panic!("expected done, got {verdict:?}");
        };
        let [object] = listed[..] else {
            panic!("expected one listed demux, got {listed:?}");
        };
        object
    }

    fn detail(fake: &FakeBackend, object: ObjectRef) -> DpdmuxDetail {
        fake.observe_dpdmux(FakeBackend::DEFAULT_ROOT, object)
            .expect("the detail")
    }

    fn face(fake: &FakeBackend, interface: Interface<Demuxes>) -> DpswIfFace {
        detail(fake, interface.object()).ifaces[&interface.index]
            .face
            .clone()
    }

    /// Interface `interface` of the demux `object`.
    fn at(object: ObjectRef, interface: u32) -> Interface<Demuxes> {
        Interface::new(object.ordinal(), interface)
    }

    fn driver() -> RawDriver {
        RawDriver::from("dpaa2_evb")
    }

    fn sent(fake: &FakeBackend, act: &str) -> bool {
        fake.audit().iter().any(|entry| entry.starts_with(act))
    }

    #[test]
    fn the_bound_takes_the_uplink_and_every_downlink() {
        assert!(dpdmux_port_bound(0, 2));
        assert!(dpdmux_port_bound(2, 2));
        assert!(!dpdmux_port_bound(3, 2));
    }

    #[test]
    fn a_default_interface_above_the_downlink_count_is_refused() {
        let values = DemuxCreate {
            default_if: DefaultInterface::new(3).ok(),
            ..given(2)
        };
        assert!(matches!(values.configuration(), Err(Error::Config(_))));
        let values = DemuxCreate {
            default_if: DefaultInterface::new(2).ok(),
            ..given(2)
        };
        assert_eq!(
            values.configuration().map(|block| block.default_if).ok(),
            Some(2)
        );
    }

    #[test]
    fn a_create_lists_the_demux_with_its_uplink_and_downlinks() {
        let fake = FakeBackend::new();
        let object = created(&fake, &given(2));
        let read = detail(&fake, object);
        assert_eq!(read.method, Some(Method::Mac));
        assert_eq!(read.num_ifs, Some(2));
        assert_eq!(read.default_if, Some(KERNEL_CFG.default_if));
        assert_eq!(read.max_dmat_entries, Some(KERNEL_CFG.max_dmat_entries));
        assert_eq!(read.max_mc_groups, Some(KERNEL_CFG.max_mc_groups));
        let faces: Vec<_> = read.ifaces.into_iter().map(|(k, i)| (k, i.face)).collect();
        assert_eq!(
            faces,
            (0..=2)
                .map(|k| (k, DpswIfFace::Disconnected))
                .collect::<Vec<_>>()
        );
        let (_, row) = holding(&fake, object)
            .expect("the listings")
            .expect("listed");
        assert!(!row.plugged);
    }

    #[test]
    fn a_destroy_unlists_the_demux() {
        let fake = FakeBackend::new();
        let object = created(&fake, &given(1));
        let verdict = destroy::<Demuxes, _, _, _>(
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

    #[test]
    fn a_destroy_of_a_bound_demux_is_refused_naming_the_destroy() {
        let fake = FakeBackend::new();
        let object = created(&fake, &given(1));
        let fake = fake.with_bound_object(object, driver());
        let error = failed(
            Demuxes::destroy(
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
        let label = ConstructName::from("mux1");
        Demuxes::config(
            &Run::new(fake, fake, FakeBackend::DEFAULT_ROOT),
            &LabelOperands { object, label },
        )
    }

    #[test]
    fn a_config_sets_the_label_the_listing_row_shows() {
        let fake = FakeBackend::new();
        let object = created(&fake, &given(1));
        labelled(&fake, object).expect("the config");
        let (_, row) = holding(&fake, object)
            .expect("the listings")
            .expect("listed");
        assert_eq!(row.label.as_str(), "mux1");
    }

    #[test]
    fn a_wire_label_set_that_does_not_take_fails_the_config() {
        let fake = FakeBackend::new();
        let object = created(&fake, &given(1));
        let fake = fake.with_wire_label_set_that_does_not_take();
        let error = failed(labelled(&fake, object), "the label did not take");
        assert_eq!(act_of(&error).verb, ActVerb::Config);
        assert!(matches!(
            &error.cause,
            Error::LabelNotTaken { asked, read, .. } if asked.as_str() == "mux1" && read.as_str() == "mux0"
        ));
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
        interface: Interface<Demuxes>,
        peer: Peer,
        plug: bool,
    ) -> Result<Settled, ActError> {
        let operands = ConnectOperands::new(interface, peer, plug).expect("a legal pair");
        Demuxes::connect(&Run::new(fake, fake, FakeBackend::DEFAULT_ROOT), &operands)
    }

    const PORT: DpmacId = DpmacId::new(7);

    #[test]
    fn a_connect_of_the_uplink_to_a_port_reads_back_the_port() {
        let fake = FakeBackend::new();
        let interface = at(created(&fake, &given(1)), 0);
        connected(&fake, interface, Peer::Port(PORT), true).expect("the connect");
        let expected = DpswIfFace::Connected(peer_object(&Peer::Port(PORT)));
        assert_eq!(face(&fake, interface), expected);
    }

    #[test]
    fn a_connect_of_a_downlink_plugs_the_network_interface_then_connects() {
        let fake = FakeBackend::new();
        let interface = at(created(&fake, &given(2)), 2);
        let peer = network_interface(&fake);
        assert!(!plugged(&fake, peer));
        connected(&fake, interface, Peer::Interface(peer), true).expect("the connect");
        assert!(plugged(&fake, peer));
        let row = holding(&fake, interface.object()).expect("the listings");
        assert!(
            !row.expect("listed").1.plugged,
            "the demux is never plugged"
        );
        let expected = DpswIfFace::Connected(interface_object(peer));
        assert_eq!(face(&fake, interface), expected);
    }

    #[test]
    fn a_connect_of_a_downlink_without_the_plug_leaves_the_peer_unplugged() {
        let fake = FakeBackend::new();
        let interface = at(created(&fake, &given(1)), 1);
        let peer = network_interface(&fake);
        connected(&fake, interface, Peer::Interface(peer), false).expect("the connect");
        assert!(!plugged(&fake, peer));
        let expected = DpswIfFace::Connected(interface_object(peer));
        assert_eq!(face(&fake, interface), expected);
    }

    #[test]
    fn an_illegal_pair_has_no_operands() {
        let object = ObjectRef::new(Family::Dpdmux, 1);
        let network = DpniId::new(3);
        for (index, peer) in [(0, Peer::Interface(network)), (1, Peer::Port(PORT))] {
            let offered = peer_object(&peer);
            let refused = ConnectOperands::new(at(object, index), peer, true);
            assert!(matches!(
                refused,
                Err(Error::DemuxIllegalEdge(IllegalEdge { interface, peer }))
                    if interface == index && peer == offered
            ));
        }
    }

    #[test]
    fn a_connect_past_the_last_downlink_is_refused_before_any_act() {
        let fake = FakeBackend::new();
        let object = created(&fake, &given(2));
        let peer = network_interface(&fake);
        let error = failed(
            connected(&fake, at(object, 3), Peer::Interface(peer), true),
            "no such interface",
        );
        assert_eq!(act_of(&error).verb, ActVerb::Connect);
        assert!(matches!(
            error.cause,
            Error::DemuxInterfaceOverflow(InterfaceOverflow {
                num_ifs: 2,
                interface: 3
            })
        ));
        assert!(!sent(&fake, "connect_demux_port"));
        assert!(!plugged(&fake, peer));
    }

    #[test]
    fn a_connect_that_does_not_take_fails_naming_the_demux_interface() {
        let fake = FakeBackend::new().with_interface_connect_that_does_not_take();
        let interface = at(created(&fake, &given(1)), 0);
        let error = failed(
            connected(&fake, interface, Peer::Port(PORT), true),
            "not connected",
        );
        assert_eq!(act_of(&error).verb, ActVerb::Connect);
        assert!(matches!(
            error.cause,
            Error::ConnectionNotTaken { object, .. } if object == interface.endpoint()
        ));
    }

    fn disconnected(
        fake: &FakeBackend,
        interface: Interface<Demuxes>,
    ) -> Result<Settled, ActError> {
        Demuxes::disconnect(
            &Run::new(fake, fake, FakeBackend::DEFAULT_ROOT),
            &DisconnectOperands { interface },
        )
    }

    #[test]
    fn a_disconnect_of_the_uplink_leaves_it_facing_nothing() {
        let fake = FakeBackend::new();
        let interface = at(created(&fake, &given(1)), 0);
        connected(&fake, interface, Peer::Port(PORT), true).expect("the connect");
        disconnected(&fake, interface).expect("the disconnect");
        assert_eq!(face(&fake, interface), DpswIfFace::Disconnected);
    }

    #[test]
    fn a_disconnect_of_a_downlink_is_refused_before_any_act() {
        let fake = FakeBackend::new();
        let interface = at(created(&fake, &given(1)), 1);
        let peer = network_interface(&fake);
        connected(&fake, interface, Peer::Interface(peer), true).expect("the connect");
        let audited = fake.audit().len();
        let error = failed(disconnected(&fake, interface), "destroy only");
        assert_eq!(act_of(&error).verb, ActVerb::Disconnect);
        assert!(matches!(
            error.cause,
            Error::EdgeDestroyOnly { object, peer: read }
                if object == interface.endpoint() && read == interface_object(peer)
        ));
        assert_eq!(fake.audit().len(), audited, "no act is sent");
        let expected = DpswIfFace::Connected(interface_object(peer));
        assert_eq!(face(&fake, interface), expected);
    }

    #[test]
    fn a_disconnect_that_does_not_take_fails_naming_the_demux_interface() {
        let fake = FakeBackend::new().with_interface_disconnect_that_does_not_take();
        let interface = at(created(&fake, &given(1)), 0);
        connected(&fake, interface, Peer::Port(PORT), true).expect("the connect");
        let error = failed(disconnected(&fake, interface), "still connected");
        assert_eq!(act_of(&error).verb, ActVerb::Disconnect);
        assert!(matches!(
            error.cause,
            Error::StillConnected { object, peer }
                if object == interface.endpoint() && peer == peer_object(&Peer::Port(PORT))
        ));
    }

    fn unbound(fake: &FakeBackend, object: ObjectRef) -> Result<Settled, ActError> {
        Demuxes::unbind(
            &Run::new(fake, fake, FakeBackend::DEFAULT_ROOT),
            &UnbindOperands { object },
        )
    }

    #[test]
    fn an_unbind_leaves_the_demux_with_no_driver() {
        let fake = FakeBackend::new();
        let object = created(&fake, &given(1));
        let fake = fake.with_bound_object(object, driver());
        unbound(&fake, object).expect("the unbind");
        assert_eq!(fake.driver_of(&object).expect("the driver"), None);
    }

    #[test]
    fn an_unbind_that_leaves_the_driver_fails_naming_the_unbind() {
        let fake = FakeBackend::new().with_object_unbind_that_leaves_the_driver();
        let object = created(&fake, &given(1));
        let fake = fake.with_bound_object(object, driver());
        let error = failed(unbound(&fake, object), "still bound");
        assert_eq!(act_of(&error).verb, ActVerb::Unbind);
        assert!(matches!(error.cause, Error::StillBound { object: bound, .. } if bound == object));
    }
}
