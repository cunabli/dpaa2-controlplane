//! The backend-neutral `McControl` contract suite (mc-portal-backend, bead
//! dpaa2-controlplane-lah.15.3). Each case is written once against the trait; a backend
//! plugs in by supplying a [`Backend`] — a constructor per [`State`] plus its expectation
//! hooks — and instantiating [`mc_contract_suite!`]. Backend-specific detail (restool argv,
//! text-parse goldens) stays in that backend's own tests.

use dpaa2_api::contract::McControl;
use dpaa2_api::core::error::Error;
use dpaa2_api::core::family::Family;
use dpaa2_api::core::model::{DpmacId, DpniId, DprcId, MacAddr, ObjectRef};
use dpaa2_api::core::types::ConstructName;
use dpaa2_api::families::dpmac::{self, CounterRead, CounterReadout};
use dpaa2_api::families::dpni::{DpniCfg, LinkState};
use dpaa2_api::families::dpsw::{
    BroadcastCfg, ComponentType, FdbAgingTime, FloodingCfg, MaxFdbEntries, MaxFdbMcGroups, MaxFdbs,
    MaxVlans, NumIfs,
};
use dpaa2_api::intent::compiled::Attributes;

/// The board state a backend is built over. Every backend realizes the same state from its
/// own fakes (restool: golden text fixtures; a portal: canned response frames).
#[derive(Debug, Clone, Copy)]
pub enum State {
    /// `dprc.1` holds dpni.0 and dpni.7 (dpni.0 connected to dpmac.7) and dpmac.17/3/7;
    /// dpmac.7 is a phy-managed XFI 10G link with a full 28-counter readout, and a DPNI
    /// create yields dpni.7.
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
            connect_succeeds,
            destroy_succeeds,
            observe_dpmac_reads_the_phy_link_counters_known,
            observe_dpmac_reads_the_fixed_caui_link_as_other_serdes,
            observe_dpmac_dead_read_is_a_typed_failure,
            pool_destroy_succeeds,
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
            create_dpsw_in_returns_the_ref_labelled_and_unplugged,
            create_dpdmux_in_returns_the_ref_labelled_and_unplugged,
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
        .observe_dpsw(DprcId::ROOT, ObjectRef::new(Family::Dpsw, 3))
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
            dpaa2_mc::default_dpio_cfg(),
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
