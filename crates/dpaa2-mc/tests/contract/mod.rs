//! The backend-neutral `McControl` contract suite (mc-portal-backend, bead
//! dpaa2-controlplane-lah.15.3). Each case is written once against the trait; a backend
//! plugs in by supplying a [`Backend`] — a constructor per [`State`] plus its expectation
//! hooks — and instantiating [`mc_contract_suite!`]. Backend-specific detail (restool argv,
//! text-parse goldens) stays in that backend's own tests.

use dpaa2_api::contract::{DpseciPortalReadout, DpswIfFace};
use dpaa2_api::families::dpseci::DpseciOpt;
use std::fmt::Write as _;

use dpaa2_api::contract::fake::FakeBackend;
use dpaa2_api::contract::{McControl, Probe, Readback, WireRead};
use dpaa2_api::core::error::Error;
use dpaa2_api::core::family::Family;
use dpaa2_api::core::model::{DpmacId, DpniId, DprcId, MacAddr, ObjectRef};
use dpaa2_api::core::types::ConstructName;
use dpaa2_api::families::dpci::{DpciAttributes, DpciPeer};
use dpaa2_api::families::dpdcei::{DpdceiAttributes, Engine};
use dpaa2_api::families::dpdmai::DpdmaiAttributes;
use dpaa2_api::families::dpdmux::{DpdmuxOpt, Method};
use dpaa2_api::families::dpmac::{self, CounterRead, CounterReadout};
use dpaa2_api::families::dpni::{DpniCfg, LinkState};
use dpaa2_api::families::dprtc::DprtcAttributes;
use dpaa2_api::families::dpsw::{
    BroadcastCfg, ComponentType, DpswCounterRead, FdbAgingTime, FloodingCfg, IfLinkState,
    MaxFdbEntries, MaxFdbMcGroups, MaxFdbs, MaxVlans, NumIfs,
};
use dpaa2_api::intent::compiled::Attributes;

/// The board state a backend is built over. Every backend realizes the same state from its
/// own fakes (restool: golden text fixtures; a portal: canned response frames).
#[derive(Debug, Clone, Copy)]
pub enum State {
    /// `dprc.1` holds dpni.0 and dpni.7 (dpni.0 connected to dpmac.7) and dpmac.17/3/7;
    /// dpmac.7 is a phy-managed XFI 10G link with a full 28-counter readout, and a DPNI
    /// create yields dpni.7. The root also lists the child `dprc.2` ("vpp", default
    /// options) holding dpni.8 ("lan1", unplugged) and dpbp.4 (plugged).
    Populated,
    /// [`State::Populated`], but the MC refuses every DPNI create.
    DpniCreateRefused,
    /// dpmac.5 is a fixed CAUI 25G link with a full 28-counter readout.
    DpmacFixed,
    /// Every dpmac read dies in transport, leaving no observable state.
    DpmacReadDies,
}

/// One backend's instantiation: a constructor per [`State`] and the hooks the cases use to
/// observe effects the trait itself does not return.
pub struct Backend<M> {
    /// Builds the backend over `state`.
    pub build: fn(State) -> M,
    /// The `(object, label)` stamps the backend issued, in order.
    pub labels_stamped: fn(&M) -> Vec<(String, String)>,
    /// The objects the backend plugged, in order.
    pub plugged: fn(&M) -> Vec<String>,
}

/// Expands to one `#[test]` per contract case, run against `$backend` (an expression
/// yielding a [`Backend`]). A second backend needs only a new `$backend`.
macro_rules! mc_contract_suite {
    ($backend:expr) => {
        mc_contract_suite!(@cases $backend;
            observe_census_matches_the_fixture_state,
            set_mac_succeeds,
            dpni_get_link_state_reads_the_link_up,
            observe_dpsw_reads_the_attributes,
            destroy_dpsw_succeeds,
            destroy_dpdmux_succeeds,
            destroy_dpseci_succeeds,
            observe_dpseci_reads_the_queues_and_priorities,
            connect_succeeds,
            destroy_succeeds,
            observe_dpmac_reads_the_phy_link_counters_known,
            observe_dpmac_reads_the_fixed_caui_link_as_other_serdes,
            observe_dpmac_dead_read_is_a_typed_failure,
            pool_destroy_succeeds,
            observe_containers_reads_the_child,
            observe_container_reads_one_child_or_none,
            observe_pool_reads_the_family_rows,
            dprc_get_connection_reads_the_far_end,
            read_inventory_offers_the_dpmacs_labels_and_ceilings,
            dprc_wiring_verbs_succeed,
            set_label_stamps_the_dpni,
            dprc_set_label_stamps_the_container,
            dprc_assign_plugs_in_place,
            dprc_assign_moves_and_unassign_returns,
            dprc_set_locked_succeeds,
            dprc_create_returns_the_new_child,
            dprc_destroy_succeeds,
            wire_read_dpci_with_a_peer_and_the_link_up,
            wire_read_dpci_with_no_peer_and_the_link_down,
            wire_read_dpdcei_reads_both_engines,
            wire_read_dpdmai_reads_the_attributes,
            wire_read_dprtc_reads_the_id,
        );
    };
    // The dispatch-altitude composites: a backend runs them whole only when every leg
    // rides it, so the portal meets them through the dispatch
    // (portal-carried-surface design D4).
    (@dispatch $backend:expr) => {
        mc_contract_suite!(@cases $backend;
            create_returns_the_read_back_id_and_stamps_the_label,
            create_refusal_is_a_typed_failure_with_no_stamp,
            create_dpni_in_returns_the_id_labelled_and_plugged_in_the_child,
            dpio_create_returns_the_created_ref_labelled_and_plugged,
            dpbp_create_returns_the_created_ref_labelled_and_plugged,
            dpmcp_create_returns_the_created_ref_labelled_and_plugged,
            dpcon_create_returns_the_created_ref_labelled_and_plugged,
            create_dpsw_in_returns_the_ref_labelled_and_unplugged,
            create_dpdmux_in_returns_the_ref_labelled_and_unplugged,
            observe_dpdmux_reads_the_composed_detail,
        );
    };
    (@cases $backend:expr; $($case:ident),+ $(,)?) => {
        $(
            #[test]
            fn $case() {
                $crate::contract::$case(&$backend);
            }
        )+
    };
}

/// The census over [`State::Populated`]: two DPNIs, three DPMACs, dpni.0 wired to dpmac.7.
pub fn observe_census_matches_the_fixture_state<M: McControl>(b: &Backend<M>) {
    let topo = (b.build)(State::Populated).observe().expect("observe");
    assert_eq!(topo.dpnis.len(), 2);
    assert_eq!(topo.dpmacs.len(), 3);
    assert_eq!(topo.dpnis[0].connected_to, Some(DpmacId::new(7)));
}

/// A create returns the MC-assigned id and stamps the construct name on exactly that id.
pub fn create_returns_the_read_back_id_and_stamps_the_label<M: McControl>(b: &Backend<M>) {
    let mc = (b.build)(State::Populated);
    let id = mc
        .create_dpni(&ConstructName::from("wan0"), &DpniCfg::defaults())
        .expect("create");
    assert_eq!(id, DpniId::new(7));
    assert_eq!(
        (b.labels_stamped)(&mc),
        vec![("dpni.7".to_owned(), "wan0".to_owned())]
    );
}

/// A refused create surfaces as `Error::Backend`, or on the portal as the typed ambiguous
/// refusal its errno-only answer yields (mc-portal-backend design D9), and stamps no label.
pub fn create_refusal_is_a_typed_failure_with_no_stamp<M: McControl>(b: &Backend<M>) {
    let mc = (b.build)(State::DpniCreateRefused);
    let err = mc
        .create_dpni(&ConstructName::from("wan0"), &DpniCfg::defaults())
        .expect_err("dpni create refused");
    assert!(
        matches!(err, Error::Backend(_) | Error::PortalAmbiguous { .. }),
        "got {err:?}"
    );
    assert_eq!((b.labels_stamped)(&mc), Vec::<(String, String)>::new());
}

/// A child create returns the MC-assigned id, labelled and then plugged.
pub fn create_dpni_in_returns_the_id_labelled_and_plugged_in_the_child<M: McControl>(
    b: &Backend<M>,
) {
    let mc = (b.build)(State::Populated);
    let id = mc
        .create_dpni_in(
            DprcId::new(2),
            &DpniCfg::defaults(),
            &ConstructName::from("wan1"),
        )
        .expect("create");
    assert_eq!(id, DpniId::new(7));
    assert_eq!(
        (b.labels_stamped)(&mc),
        vec![("dpni.7".to_owned(), "wan1".to_owned())]
    );
    assert_eq!((b.plugged)(&mc), vec!["dpni.7".to_owned()]);
}

/// dpni.7's link reads up.
pub fn dpni_get_link_state_reads_the_link_up<M: McControl>(b: &Backend<M>) {
    let state = (b.build)(State::Populated)
        .dpni_get_link_state(DpniId::new(7))
        .expect("link state");
    assert_eq!(state, LinkState::Up);
}

/// dpsw.3's attributes read back typed. The per-interface block is not compared: the portal
/// reads the attributes alone (ruling R-3.3-1 on bead dpaa2-controlplane-teb.9).
pub fn observe_dpsw_reads_the_attributes<M: McControl>(b: &Backend<M>) {
    let d = (b.build)(State::Populated)
        .observe_dpsw(FakeBackend::DEFAULT_ROOT, ObjectRef::new(Family::Dpsw, 3))
        .expect("observe");
    assert_eq!(d.num_ifs.map(NumIfs::get), Some(2));
    assert_eq!(d.max_vlans.map(MaxVlans::get), Some(16));
    assert_eq!(d.max_fdbs.map(MaxFdbs::get), Some(2));
    assert_eq!(d.max_fdb_entries.map(MaxFdbEntries::get), Some(1024));
    assert_eq!(d.fdb_aging_time.map(FdbAgingTime::get), Some(300));
    assert_eq!(d.max_fdb_mc_groups.map(MaxFdbMcGroups::get), Some(32));
    assert_eq!(d.mem_size, Some(768));
    assert_eq!(d.component_type, Some(ComponentType::CVlan));
    assert_eq!(d.flooding_cfg, Some(FloodingCfg::PerFdb));
    assert_eq!(d.broadcast_cfg, Some(BroadcastCfg::PerFdb));
    let opts = d.options.expect("options read");
    assert!(opts.named().is_empty() && opts.escapes().is_empty());
}

/// A destroy of the existing dpsw.3 succeeds once its absence is witnessed.
pub fn destroy_dpsw_succeeds<M: McControl>(b: &Backend<M>) {
    (b.build)(State::Populated)
        .destroy_dpsw(None, &ObjectRef::new(Family::Dpsw, 3))
        .expect("destroy");
}

/// A destroy of the existing dpdmux.2 succeeds once its absence is witnessed.
pub fn destroy_dpdmux_succeeds<M: McControl>(b: &Backend<M>) {
    (b.build)(State::Populated)
        .destroy_dpdmux(None, &ObjectRef::new(Family::Dpdmux, 2))
        .expect("destroy");
}

/// A destroy of the existing dpseci.0 succeeds once its absence is witnessed.
pub fn destroy_dpseci_succeeds<M: McControl>(b: &Backend<M>) {
    (b.build)(State::Populated)
        .destroy_dpseci(None, &ObjectRef::new(Family::Dpseci, 0))
        .expect("destroy");
}

/// A dpsw create returns the created ref, labelled and left unplugged.
pub fn create_dpsw_in_returns_the_ref_labelled_and_unplugged<M: McControl>(b: &Backend<M>) {
    let cfg = dpaa2_api::plan::dpsw::cfg_from_attributes(&Attributes::Dpsw {
        num_ifs: 2,
        max_fdbs: 2,
        max_fdb_entries: 1024,
        per_fdb_flooding: true,
        per_fdb_broadcast: true,
        ctrl_if: true,
    })
    .expect("bindable");
    let mc = (b.build)(State::Populated);
    let dpsw = mc
        .create_dpsw_in(Some(DprcId::new(2)), &cfg, &ConstructName::from("sw0"))
        .expect("create");
    assert_eq!(dpsw, ObjectRef::new(Family::Dpsw, 3));
    assert_eq!(
        (b.labels_stamped)(&mc),
        vec![("dpsw.3".to_owned(), "sw0".to_owned())]
    );
    assert_eq!((b.plugged)(&mc), Vec::<String>::new());
}

/// A dpdmux create returns the created ref, labelled and left unplugged.
pub fn create_dpdmux_in_returns_the_ref_labelled_and_unplugged<M: McControl>(b: &Backend<M>) {
    let mc = (b.build)(State::Populated);
    let dpdmux = mc
        .create_dpdmux_in(
            Some(DprcId::new(2)),
            &dpaa2_api::families::dpdmux::KERNEL_CFG,
            &ConstructName::from("mux0"),
        )
        .expect("create");
    assert_eq!(dpdmux, ObjectRef::new(Family::Dpdmux, 5));
    assert_eq!(
        (b.labels_stamped)(&mc),
        vec![("dpdmux.5".to_owned(), "mux0".to_owned())]
    );
    assert_eq!((b.plugged)(&mc), Vec::<String>::new());
}

/// The 12 dpdmux counter names `dpdmux info` prints, in counter-id order.
pub const DPDMUX_COUNTERS: [&str; 12] = [
    "ingress_all_frames",
    "ingress_all_bytes",
    "ingress_filtered_frames",
    "ingress_discarded_frames",
    "ingress_multicast_frames",
    "ingress_multicast_bytes",
    "ingress_broadcast_frames",
    "ingress_broadcast_bytes",
    "egress_all_frames",
    "egress_all_bytes",
    "egress_discarded_frames",
    "ingress_nobuffer_discards",
];

/// The [`State::Populated`] dpdmux.2 as `dpdmux info` prints it (`restool/dpdmux_commands.c`
/// `print_dpdmux_attr_v10`): plugged, MAC method, `BRIDGE_EN`, one downlink; interface 0 faces
/// dpmac.4 with the link up, interface 1 faces dpni.7 with the link down; every max frame
/// length 1536, and counter `c` of interface `k` reads `100 * k + c`. A portal fake answers the
/// same facts frame by frame.
#[must_use]
pub fn dpdmux_info_text() -> String {
    let mut text =
        String::from("dpdmux version: 6.10\ndpdmux id: 2\nplugged state: plugged\nendpoints:\n");
    for (k, (peer, link)) in [("dpmac.4", "up"), ("dpni.7", "down")].iter().enumerate() {
        writeln!(
            text,
            "interface {k}:\n\tconnection: {peer}\n\tlink state: {link}\n\tmax frame length: 1536"
        )
        .expect("a string write");
        for (c, name) in DPDMUX_COUNTERS.iter().enumerate() {
            writeln!(text, "\t{name}: {}", 100 * k + c).expect("a string write");
        }
    }
    text + "dpdmux_attr.options value is: 0x2\n\tDPDMUX_OPT_BRIDGE_EN\n\
            DPDMUX address table method: DPDMUX_METHOD_MAC\n\
            DPDMUX manipulation type: DPDMUX_MANIP_NONE\n\
            number of interfaces (excluding the uplink interface): 1\n\
            default interface: 0\n\
            frame storage memory size: 0\n"
}

/// dpdmux.2's detail, the plugged bit and the far ends included, which the census judges
/// (`plan::dpdmux::observed_face_of`). The gated table sizes are absent at the pinned
/// version, never zero.
pub fn observe_dpdmux_reads_the_composed_detail<M: McControl>(b: &Backend<M>) {
    let d = (b.build)(State::Populated)
        .observe_dpdmux(FakeBackend::DEFAULT_ROOT, ObjectRef::new(Family::Dpdmux, 2))
        .expect("observe");
    assert_eq!(d.id, Some(2));
    assert_eq!(d.plugged, Some(true));
    let opts = d.options.as_ref().expect("options read");
    assert_eq!(
        opts.named().iter().copied().collect::<Vec<_>>(),
        [DpdmuxOpt::BridgeEn]
    );
    assert_eq!(d.method, Some(Method::Mac));
    assert_eq!(d.manip.as_deref(), Some("DPDMUX_MANIP_NONE"));
    assert_eq!(
        (d.num_ifs, d.default_if, d.mem_size),
        (Some(1), Some(0), Some(0))
    );
    assert_eq!(
        (
            d.max_dmat_entries,
            d.max_mc_groups,
            d.max_vlan_ids,
            d.custom_key_size
        ),
        (None, None, None, None)
    );
    let faces: Vec<_> = d
        .ifaces
        .iter()
        .map(|(k, i)| (*k, i.face.clone(), i.link))
        .collect();
    assert_eq!(
        faces,
        [
            (
                0,
                DpswIfFace::Connected(ObjectRef::new(Family::Dpmac, 4)),
                Some(IfLinkState::Up)
            ),
            (
                1,
                DpswIfFace::Connected(ObjectRef::new(Family::Dpni, 7)),
                Some(IfLinkState::Down)
            ),
        ]
    );
    for (k, iface) in &d.ifaces {
        assert_eq!(iface.max_frame_length, Some(1536));
        let rows = iface.counters.rows();
        assert_eq!(rows.len(), 12);
        let base = u64::from(*k) * 100;
        assert_eq!(
            rows[0],
            (DPDMUX_COUNTERS[0].to_owned(), DpswCounterRead::Known(base))
        );
        assert_eq!(
            rows[11],
            (
                DPDMUX_COUNTERS[11].to_owned(),
                DpswCounterRead::Known(base + 11)
            )
        );
    }
}

/// dpseci.0 reads its eight queues at priority 2. restool reads the options and API
/// version over a privileged portal it may not hold, so that half is either read (`HAS_CG`,
/// API 5.4) or the honest unobservable form, never anything else (dpseci-typestate design D5).
pub fn observe_dpseci_reads_the_queues_and_priorities<M: McControl>(b: &Backend<M>) {
    let d = (b.build)(State::Populated)
        .observe_dpseci(FakeBackend::DEFAULT_ROOT, ObjectRef::new(Family::Dpseci, 0))
        .expect("observe");
    assert_eq!((d.num_tx_queues, d.num_rx_queues), (Some(8), Some(8)));
    assert_eq!(d.tx_priorities, vec![2; 8]);
    match d.portal {
        DpseciPortalReadout::Observed {
            options,
            api_major,
            api_minor,
        } => {
            assert_eq!((api_major, api_minor), (5, 4));
            assert!(options.contains(DpseciOpt::HasCg) && options.escapes().is_empty());
        }
        DpseciPortalReadout::Unobservable { .. } => {}
    }
}

/// `set_mac` on an existing DPNI succeeds.
pub fn set_mac_succeeds<M: McControl>(b: &Backend<M>) {
    (b.build)(State::Populated)
        .set_mac(DpniId::new(7), MacAddr::new([2, 0, 0, 0, 0, 7]))
        .expect("set mac");
}

/// `connect` of an existing DPNI to an existing DPMAC succeeds.
pub fn connect_succeeds<M: McControl>(b: &Backend<M>) {
    (b.build)(State::Populated)
        .connect(DpniId::new(7), DpmacId::new(3))
        .expect("connect");
}

/// `destroy` of an existing DPNI succeeds.
pub fn destroy_succeeds<M: McControl>(b: &Backend<M>) {
    (b.build)(State::Populated)
        .destroy(DpniId::new(7))
        .expect("destroy");
}

/// A pool destroy of an existing dpbp succeeds.
pub fn pool_destroy_succeeds<M: McControl>(b: &Backend<M>) {
    (b.build)(State::Populated)
        .pool_destroy(&ObjectRef::new(Family::Dpbp, 0))
        .expect("pool destroy");
}

/// A dpio create returns the created ref, labelled and plugged.
pub fn dpio_create_returns_the_created_ref_labelled_and_plugged<M: McControl>(b: &Backend<M>) {
    let mc = (b.build)(State::Populated);
    let dpio = mc
        .dpio_create(
            None,
            dpaa2_api::families::dpio::default_dpio_cfg(),
            &ConstructName::from("vpp"),
        )
        .expect("create");
    assert_eq!(dpio, ObjectRef::new(Family::Dpio, 4));
    assert_eq!(
        (b.labels_stamped)(&mc),
        vec![("dpio.4".to_owned(), "vpp".to_owned())]
    );
    assert_eq!((b.plugged)(&mc), vec!["dpio.4".to_owned()]);
}

fn pool_created<M: McControl>(b: &Backend<M>, mc: &M, created: ObjectRef, object: ObjectRef) {
    assert_eq!(created, object);
    assert_eq!(
        (b.labels_stamped)(mc),
        vec![(object.to_string(), "vpp".to_owned())]
    );
    assert_eq!((b.plugged)(mc), vec![object.to_string()]);
}

/// A dpbp create returns the created ref, labelled and plugged (bead dpaa2-controlplane-teb.12).
pub fn dpbp_create_returns_the_created_ref_labelled_and_plugged<M: McControl>(b: &Backend<M>) {
    let mc = (b.build)(State::Populated);
    let dpbp = mc
        .dpbp_create(None, &ConstructName::from("vpp"))
        .expect("create");
    pool_created(b, &mc, dpbp, ObjectRef::new(Family::Dpbp, 1));
}

/// A dpmcp create returns the created ref, labelled and plugged (bead dpaa2-controlplane-teb.12).
pub fn dpmcp_create_returns_the_created_ref_labelled_and_plugged<M: McControl>(b: &Backend<M>) {
    let mc = (b.build)(State::Populated);
    let dpmcp = mc
        .dpmcp_create(None, &ConstructName::from("vpp"))
        .expect("create");
    pool_created(b, &mc, dpmcp, ObjectRef::new(Family::Dpmcp, 2));
}

/// A dpcon create at 5 priorities is labelled and plugged (bead dpaa2-controlplane-teb.12).
pub fn dpcon_create_returns_the_created_ref_labelled_and_plugged<M: McControl>(b: &Backend<M>) {
    let mc = (b.build)(State::Populated);
    let priorities = dpaa2_api::families::dpio::Priorities::new(5).expect("in range");
    let dpcon = mc
        .dpcon_create(None, priorities, &ConstructName::from("vpp"))
        .expect("create");
    pool_created(b, &mc, dpcon, ObjectRef::new(Family::Dpcon, 3));
}

/// The phy dpmac reads back typed, with every counter `Known` and a present zero kept as
/// `Known(0)`, never absence (DPMAC-I7).
pub fn observe_dpmac_reads_the_phy_link_counters_known<M: McControl>(b: &Backend<M>) {
    let obs = (b.build)(State::Populated)
        .observe_dpmac(DpmacId::new(7))
        .expect("observe");
    assert_eq!(obs.eth_if, dpmac::EthIf::OtherSerdesProtocol);
    assert_eq!(obs.link_type, dpmac::LinkType::PhyManaged);
    assert_eq!(obs.mac, MacAddr::new([0, 0, 0, 0, 0, 0x29]));
    assert_eq!(obs.max_rate, 10_000);
    let CounterReadout::Vocabulary(vals) = &obs.counters else {
        panic!("expected a vocabulary readout, got {:?}", obs.counters);
    };
    assert_eq!(vals.len(), 28);
    assert_eq!(
        vals[0],
        ("rx all frames".to_owned(), CounterRead::Known(142_537))
    );
    assert_eq!(vals[2].1, CounterRead::Known(0));
    assert_eq!(vals[27].1, CounterRead::Known(18_995_221));
}

/// CAUI is the second non-USXGMII interface mapping to `OtherSerdesProtocol`.
pub fn observe_dpmac_reads_the_fixed_caui_link_as_other_serdes<M: McControl>(b: &Backend<M>) {
    let obs = (b.build)(State::DpmacFixed)
        .observe_dpmac(DpmacId::new(5))
        .expect("observe");
    assert_eq!(obs.eth_if, dpmac::EthIf::OtherSerdesProtocol);
    assert_eq!(obs.link_type, dpmac::LinkType::Fixed);
    assert_eq!(obs.max_rate, 25_000);
    assert!(matches!(obs.counters, CounterReadout::Vocabulary(ref v) if v.len() == 28));
}

/// A dead dpmac read is `Error::Backend`, never partial state.
pub fn observe_dpmac_dead_read_is_a_typed_failure<M: McControl>(b: &Backend<M>) {
    let err = (b.build)(State::DpmacReadDies)
        .observe_dpmac(DpmacId::new(7))
        .expect_err("dead read");
    assert!(matches!(err, Error::Backend(_)), "got {err:?}");
}

/// The child container [`State::Populated`] lists.
fn populated_child() -> dpaa2_api::plan::dprc::ObservedContainer {
    use dpaa2_api::families::dprc::{ContainerState, ObservedResident, Options};
    let resident = |plugged| ObservedResident {
        origin: None,
        plugged,
    };
    dpaa2_api::plan::dprc::ObservedContainer {
        state: ContainerState::Populated,
        options: Options::DEFAULT,
        label: ConstructName::from("vpp"),
        placement: dpaa2_api::intent::compiled::Container::Root,
        residents: [
            (ObjectRef::new(Family::Dpni, 8), resident(false)),
            (ObjectRef::new(Family::Dpbp, 4), resident(true)),
        ]
        .into(),
    }
}

/// The census of the root's children: the one child, its options, label, and residents.
pub fn observe_containers_reads_the_child<M: McControl>(b: &Backend<M>) {
    let containers = (b.build)(State::Populated)
        .observe_containers()
        .expect("observe containers");
    assert_eq!(containers, [(DprcId::new(2), populated_child())].into());
}

/// A child of the root reads back whole; an id no root row lists reads absent.
pub fn observe_container_reads_one_child_or_none<M: McControl>(b: &Backend<M>) {
    let mc = (b.build)(State::Populated);
    assert_eq!(
        mc.observe_container(DprcId::new(2)).expect("observe"),
        Some(populated_child())
    );
    assert_eq!(mc.observe_container(DprcId::new(9)).expect("observe"), None);
}

/// A family's rows in the root by default, or in the named container.
pub fn observe_pool_reads_the_family_rows<M: McControl>(b: &Backend<M>) {
    use dpaa2_api::families::pool_lifecycle::{ObservedPoolObject, RawLabel};
    let mc = (b.build)(State::Populated);
    let row = |family, id, label, plugged| ObservedPoolObject {
        object: ObjectRef::new(family, id),
        label: RawLabel::from(label),
        plugged,
        drawn: false,
    };
    assert_eq!(
        mc.observe_pool(None, Family::Dpbp).expect("root pool"),
        [row(Family::Dpbp, 0, "", true)]
    );
    assert_eq!(
        mc.observe_pool(Some(DprcId::new(2)), Family::Dpni)
            .expect("child pool"),
        [row(Family::Dpni, 8, "lan1", false)]
    );
}

/// A connected dpni names its far end.
pub fn dprc_get_connection_reads_the_far_end<M: McControl>(b: &Backend<M>) {
    let peer = (b.build)(State::Populated)
        .dprc_get_connection(DpniId::new(0))
        .expect("get connection");
    assert_eq!(peer, Some(ObjectRef::new(Family::Dpmac, 7)));
}

/// The offer of each root dpmac, the root rows' raw labels, and the MC-level ceilings. The
/// cpu count is a host fact, so it is not compared.
pub fn read_inventory_offers_the_dpmacs_labels_and_ceilings<M: McControl>(b: &Backend<M>) {
    use dpaa2_api::core::inventory::{Availability, Ceiling, DpmacLinkType, EthInterface};
    let inventory = (b.build)(State::Populated)
        .read_inventory()
        .expect("read inventory");
    let ids: Vec<u32> = inventory.dpmacs.keys().map(|id| id.into_inner()).collect();
    assert_eq!(ids, [3, 7, 17]);
    let dpmac7 = &inventory.dpmacs[&DpmacId::new(7)];
    assert_eq!(
        (dpmac7.max_rate, dpmac7.eth_if, dpmac7.link_type),
        (10_000, EthInterface::Xfi, DpmacLinkType::Phy)
    );
    assert_eq!(dpmac7.avail, Availability::Foreign("eth0".to_owned()));
    assert_eq!(inventory.dpmacs[&DpmacId::new(3)].avail, Availability::Free);
    assert!(matches!(
        inventory.dpmacs[&DpmacId::new(17)].avail,
        Availability::Reserved(_)
    ));
    for (key, label) in [
        ((Family::Dpni, 0), "eth0"),
        ((Family::Dpni, 7), "wan0"),
        ((Family::Dpbp, 0), ""),
        ((Family::Dprc, 2), "vpp"),
    ] {
        assert_eq!(inventory.labels.get(&key).map(String::as_str), Some(label));
    }
    assert!(!inventory.labels.keys().any(|(f, _)| *f == Family::Dpmac));
    assert_eq!(inventory.ceilings[&Family::Dpbp], Ceiling::Counted(63));
    assert_eq!(inventory.ceilings[&Family::Dpcon], Ceiling::Counted(112));
    assert!(matches!(
        inventory.ceilings[&Family::Dpmcp],
        Ceiling::Observed { n: 203, .. }
    ));
}

/// Each wiring verb in the root: a dpni connect, a switch and a demux port connect, and a
/// disconnect.
pub fn dprc_wiring_verbs_succeed<M: McControl>(b: &Backend<M>) {
    let mc = (b.build)(State::Populated);
    let (root, dpni7) = (FakeBackend::DEFAULT_ROOT, ObjectRef::new(Family::Dpni, 7));
    mc.dprc_connect(root, DpniId::new(7), ObjectRef::new(Family::Dpmac, 3))
        .expect("dprc connect");
    mc.connect_switch_port(root, ObjectRef::new(Family::Dpsw, 3), 1, dpni7)
        .expect("switch port connect");
    mc.connect_demux_port(root, ObjectRef::new(Family::Dpdmux, 2), 1, dpni7)
        .expect("demux port connect");
    mc.dprc_disconnect(root, DpniId::new(0))
        .expect("disconnect");
}

/// A dpni relabel stamps exactly that dpni.
pub fn set_label_stamps_the_dpni<M: McControl>(b: &Backend<M>) {
    let mc = (b.build)(State::Populated);
    mc.set_label(DpniId::new(7), &ConstructName::from("lan9"))
        .expect("set label");
    assert_eq!(
        (b.labels_stamped)(&mc),
        [("dpni.7".to_owned(), "lan9".to_owned())]
    );
}

/// A container relabel stamps exactly that container.
pub fn dprc_set_label_stamps_the_container<M: McControl>(b: &Backend<M>) {
    let mc = (b.build)(State::Populated);
    mc.dprc_set_label(DprcId::new(2), &ConstructName::from("edge"))
        .expect("dprc set label");
    assert_eq!(
        (b.labels_stamped)(&mc),
        [("dprc.2".to_owned(), "edge".to_owned())]
    );
}

/// A plug-state change in place plugs exactly that object.
pub fn dprc_assign_plugs_in_place<M: McControl>(b: &Backend<M>) {
    let mc = (b.build)(State::Populated);
    mc.dprc_assign(
        FakeBackend::DEFAULT_ROOT,
        ObjectRef::new(Family::Dpbp, 0),
        None,
        Some(true),
    )
    .expect("plug");
    assert_eq!((b.plugged)(&mc), ["dpbp.0"]);
}

/// An unplugged object moves into the child, and a child's unplugged resident moves back.
pub fn dprc_assign_moves_and_unassign_returns<M: McControl>(b: &Backend<M>) {
    let mc = (b.build)(State::Populated);
    let child = DprcId::new(2);
    mc.dprc_assign(
        FakeBackend::DEFAULT_ROOT,
        ObjectRef::new(Family::Dpmac, 3),
        Some(child),
        None,
    )
    .expect("move");
    mc.dprc_unassign(
        FakeBackend::DEFAULT_ROOT,
        child,
        ObjectRef::new(Family::Dpni, 8),
    )
    .expect("unassign");
    assert_eq!((b.plugged)(&mc), Vec::<String>::new());
}

/// A child container locks.
pub fn dprc_set_locked_succeeds<M: McControl>(b: &Backend<M>) {
    (b.build)(State::Populated)
        .dprc_set_locked(DprcId::new(2), true)
        .expect("set locked");
}

/// A child create under the root returns the MC-assigned child id.
pub fn dprc_create_returns_the_new_child<M: McControl>(b: &Backend<M>) {
    use dpaa2_api::families::dprc::Options;
    let child = (b.build)(State::Populated)
        .dprc_create(
            FakeBackend::DEFAULT_ROOT,
            Options::DEFAULT,
            &ConstructName::from("edge"),
        )
        .expect("dprc create");
    assert_eq!(child, DprcId::new(3));
}

/// `dprc_destroy` of an existing child succeeds.
pub fn dprc_destroy_succeeds<M: McControl>(b: &Backend<M>) {
    (b.build)(State::Populated)
        .dprc_destroy(DprcId::new(2))
        .expect("dprc destroy");
}

/// The [`State::Populated`] tier-C objects as `<family> info` prints them, keyed by the
/// `restool <family> info <object>` argv (tier-c-families design D8): dpci.0 with peer dpci.1
/// and the link up, dpci.3 with no peer and the link down, dpdcei.0/1 on each engine,
/// dpdmai.0 with `CG_PER_PRIORITY`, and dprtc.0. A portal fake answers the same facts frame
/// by frame.
#[allow(dead_code)] // the portal binary answers in frames; only the restool shim reads it
pub const TIER_C_INFO: [(&str, &str); 6] = [
    (
        "dpci info dpci.0",
        "dpci version: 3.2\ndpci id: 0\nplugged state: plugged\nnum_priorities: 2\n\
         connected peer: dpci.1\npeer's num_of_priorities: 2\nlink status: 1 - up\n",
    ),
    (
        "dpci info dpci.3",
        "dpci version: 3.2\ndpci id: 3\nplugged state: unplugged\nnum_priorities: 1\n\
         connected peer: no peer\nlink status: 0 - down\n",
    ),
    (
        "dpdcei info dpdcei.0",
        "dpdcei version: 2.3\ndpdcei id: 0\nplugged state: plugged\n\
         DPDCEI engine: DPDCEI_ENGINE_COMPRESSION\n",
    ),
    (
        "dpdcei info dpdcei.1",
        "dpdcei version: 2.3\ndpdcei id: 1\nplugged state: plugged\n\
         DPDCEI engine: DPDCEI_ENGINE_DECOMPRESSION\n",
    ),
    (
        "dpdmai info dpdmai.0",
        "dpdmai version: 3.3\ndpdmai id: 0\nplugged state: plugged\n\
         number of priorities: 2\nnumber of queues: 4\ndpdmai.options value is: 0x1\n\
         \tDPDMAI_OPT_CG_PER_PRIORITY\n",
    ),
    (
        "dprtc info dprtc.0",
        "dprtc version: 2.1\ndprtc id: 0\nplugged state: plugged\n",
    ),
];

/// The three dpci readbacks of `dpci`, in probe order: attributes, peer, link.
fn dpci_reads<M: WireRead>(mc: &M, dpci: u32) -> [Readback; 3] {
    let dpci = ObjectRef::new(Family::Dpci, dpci);
    [
        Probe::DpciAttributes { dpci },
        Probe::DpciPeer { dpci },
        Probe::DpciLinkState { dpci },
    ]
    .map(|probe| mc.read(&probe).expect("dpci read"))
}

/// dpci.0 reads its two priorities, peer dpci.1 at two priorities, and the link up.
pub fn wire_read_dpci_with_a_peer_and_the_link_up<M: WireRead>(b: &Backend<M>) {
    assert_eq!(
        dpci_reads(&(b.build)(State::Populated), 0),
        [
            Readback::DpciAttributes(DpciAttributes {
                id: Some(0),
                num_priorities: Some(2),
            }),
            Readback::DpciPeer(Some(DpciPeer::Connected {
                id: 1,
                num_priorities: Some(2),
            })),
            Readback::DpciLinkState(Some(true)),
        ]
    );
}

/// dpci.3 reads one priority, no peer (the MC's peer id -1), and the link down.
pub fn wire_read_dpci_with_no_peer_and_the_link_down<M: WireRead>(b: &Backend<M>) {
    assert_eq!(
        dpci_reads(&(b.build)(State::Populated), 3),
        [
            Readback::DpciAttributes(DpciAttributes {
                id: Some(3),
                num_priorities: Some(1),
            }),
            Readback::DpciPeer(Some(DpciPeer::NoPeer)),
            Readback::DpciLinkState(Some(false)),
        ]
    );
}

/// dpdcei.0 and dpdcei.1 read their engines.
pub fn wire_read_dpdcei_reads_both_engines<M: WireRead>(b: &Backend<M>) {
    let mc = (b.build)(State::Populated);
    for (id, engine) in [
        (0, Some(Engine::Compression)),
        (1, Some(Engine::Decompression)),
    ] {
        let dpdcei = ObjectRef::new(Family::Dpdcei, id);
        assert_eq!(
            mc.read(&Probe::DpdceiAttributes { dpdcei })
                .expect("dpdcei read"),
            Readback::DpdceiAttributes(DpdceiAttributes {
                id: Some(id),
                engine
            })
        );
    }
}

/// dpdmai.0 reads two priorities, four queues, and the raw `CG_PER_PRIORITY` mask.
pub fn wire_read_dpdmai_reads_the_attributes<M: WireRead>(b: &Backend<M>) {
    let dpdmai = ObjectRef::new(Family::Dpdmai, 0);
    assert_eq!(
        (b.build)(State::Populated)
            .read(&Probe::DpdmaiAttributes { dpdmai })
            .expect("dpdmai read"),
        Readback::DpdmaiAttributes(DpdmaiAttributes {
            id: Some(0),
            num_priorities: Some(2),
            num_queues: Some(4),
            options: Some(0x1),
        })
    );
}

/// dprtc.0 reads its id and API version, as `dprtc info` prints both.
pub fn wire_read_dprtc_reads_the_id<M: WireRead>(b: &Backend<M>) {
    let dprtc = ObjectRef::new(Family::Dprtc, 0);
    assert_eq!(
        (b.build)(State::Populated)
            .read(&Probe::DprtcAttributes { dprtc })
            .expect("dprtc read"),
        Readback::DprtcAttributes(DprtcAttributes {
            id: Some(0),
            version: Some((2, 1))
        })
    );
}
