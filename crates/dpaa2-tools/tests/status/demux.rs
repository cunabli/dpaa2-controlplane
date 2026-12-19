//! The demux uplink map over observed dpdmux rows (dpdmux-typestate task 6.1): only an
//! uplink observed connected to a dpmac maps that dpmac to its demux. No board is touched.

use std::collections::BTreeMap;

use dpaa2_api::contract::{DpdmuxDetail, DpdmuxIfDetail, DpswIfFace};
use dpaa2_api::core::family::Family;
use dpaa2_api::core::model::{DpmacId, ObjectRef};
use dpaa2_api::families::dpdmux::{Method, ObservedOpts};
use dpaa2_api::families::dpsw::{CounterReadout, DpswCounterRead, IfLinkState};
use dpaa2_tools::status;
use dpaa2_tools::status::DemuxRow;

/// The 12 `restool dpdmux info` counter names, in print order (`restool/dpdmux_commands.c`).
const COUNTERS: [&str; 12] = [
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

/// The first `known` counters read back `value`; the tail is `Unread` (a truncated list).
fn counters(known: usize, value: u64) -> CounterReadout {
    CounterReadout::new(
        COUNTERS
            .iter()
            .enumerate()
            .map(|(i, &n)| {
                let read = if i < known {
                    DpswCounterRead::Known(value)
                } else {
                    DpswCounterRead::Unread
                };
                (n.to_owned(), read)
            })
            .collect(),
    )
}

fn iface(face: DpswIfFace, link: IfLinkState, counters: CounterReadout) -> DpdmuxIfDetail {
    DpdmuxIfDetail {
        face,
        link: Some(link),
        max_frame_length: Some(1536),
        counters,
    }
}

/// The V-DPDMUX-1 capture shape (`results/V-DPDMUX-1-rev2/step-2-probe-0.txt`): the gated
/// table sizes are absent on the pinned MC, every counter reads 0.
fn pinned_capture() -> DpdmuxDetail {
    DpdmuxDetail {
        id: Some(0),
        plugged: Some(false),
        options: Some(ObservedOpts::empty()),
        method: Some(Method::CVlanMac),
        manip: Some("DPDMUX_MANIP_NONE".to_owned()),
        num_ifs: Some(1),
        default_if: Some(0),
        mem_size: Some(1024),
        max_dmat_entries: None,
        max_mc_groups: None,
        max_vlan_ids: None,
        custom_key_size: None,
        ifaces: BTreeMap::from([
            (
                0,
                iface(
                    DpswIfFace::Connected(ObjectRef::new(Family::Dpmac, 4)),
                    IfLinkState::Down,
                    counters(12, 0),
                ),
            ),
            (
                1,
                iface(
                    DpswIfFace::Disconnected,
                    IfLinkState::NotApplicable,
                    counters(12, 0),
                ),
            ),
        ]),
    }
}

fn row(object: ObjectRef, ifaces: BTreeMap<u32, DpdmuxIfDetail>) -> DemuxRow {
    DemuxRow {
        object,
        plugged: true,
        drawn: false,
        detail: DpdmuxDetail {
            ifaces,
            ..pinned_capture()
        },
    }
}

#[test]
fn only_an_observed_uplink_dpmac_maps_to_its_demux() {
    let to_dpmac = DpswIfFace::Connected(ObjectRef::new(Family::Dpmac, 4));
    let to_dpni = DpswIfFace::Connected(ObjectRef::new(Family::Dpni, 2));
    let fed = ObjectRef::new(Family::Dpdmux, 0);
    let rows = [
        // Uplink faces dpmac.4, downlink a dpni: only the uplink maps.
        row(
            fed,
            BTreeMap::from([
                (0, iface(to_dpmac.clone(), IfLinkState::Up, counters(0, 0))),
                (1, iface(to_dpni.clone(), IfLinkState::Up, counters(0, 0))),
            ]),
        ),
        // Uplink faces a dpni (the V-DPDMUX-2 shape): no dpmac to map.
        row(
            ObjectRef::new(Family::Dpdmux, 1),
            BTreeMap::from([(0, iface(to_dpni, IfLinkState::Up, counters(0, 0)))]),
        ),
        // An unobservable uplink contributes nothing, whatever the downlink reads.
        row(
            ObjectRef::new(Family::Dpdmux, 2),
            BTreeMap::from([
                (
                    0,
                    iface(DpswIfFace::Unobservable, IfLinkState::Up, counters(0, 0)),
                ),
                (
                    1,
                    iface(
                        DpswIfFace::Connected(ObjectRef::new(Family::Dpmac, 7)),
                        IfLinkState::Up,
                        counters(0, 0),
                    ),
                ),
            ]),
        ),
    ];
    assert_eq!(
        status::mux_uplinks(&rows),
        BTreeMap::from([(DpmacId::new(4), fed)])
    );
}
