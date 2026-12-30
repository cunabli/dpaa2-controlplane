//! `dpaa2ctl object dpdmux`: the demultiplexers of the board (nested-cli task 5.1; nested-cli task 5.7).

use std::path::Path;

use dpaa2_api::contract::{DpswIfFace, KernelControl, McControl, WireRead};
use dpaa2_api::core::family::Family;
use dpaa2_api::core::model::DprcId;
use dpaa2_api::families::dpsw::DpswCounterRead;

use super::super::identity::{self, Identity};
use super::super::verbs::{
    self, Counter, InterfaceCounter, List, ListArguments, ObjectList, ReadBack, Show,
};
use crate::error::report::Failure;
use crate::report::cell::{Connection, Label, Maybe, ObjectOptions, SwitchLink};
use crate::report::{JsonOnly, Volatile};

/// The family this module reads.
pub(crate) const FAMILY: Family = Family::Dpdmux;

/// The verbs of the family.
pub(crate) struct Objects;

impl List for Objects {
    type Arguments = ListArguments;
    type Report = ObjectList;

    fn list<M: McControl>(mc: &M, arguments: &ListArguments) -> Result<ObjectList, Failure> {
        Ok(ObjectList::read(mc, FAMILY, arguments)?)
    }
}

#[derive(clap::Args, Debug)]
pub(crate) struct ShowArguments {
    #[arg(value_name = "OBJECT", value_parser = identity::of(FAMILY))]
    object: Identity,
}

crate::report::report! {
    /// One demultiplexer interface: its peer, link, largest frame and counters; `unknown` where
    /// the board printed no line, `-` where nothing applies. Interface 0 is the uplink.
    #[derive(PartialEq)]
    record DemuxInterface {
        interface: String,
        connection: JsonOnly<Option<Connection>>,
        endpoint: Option<Maybe<String>>,
        link: Option<SwitchLink>,
        max_frame_length: Option<u32>,
        counters: JsonOnly<Volatile<Vec<Counter>>>,
    }
    /// One demultiplexer: where it is held, its label, whether it is plugged, its attributes,
    /// its interfaces and their counters; `unknown` where the board printed no line.
    #[derive(PartialEq)]
    show Demux("dpdmux", 1) {
        #[serde(flatten)]
        id: Identity,
        container: String,
        label: Maybe<Label>,
        plugged: bool,
        method: Option<String>,
        manip: Option<String>,
        num_ifs: Option<u32>,
        default_if: Option<u32>,
        mem_size: Option<u16>,
        max_dmat_entries: Option<u16>,
        max_mc_groups: Option<u16>,
        max_vlan_ids: Option<u16>,
        custom_key_size: Option<u8>,
        options: Option<ObjectOptions>,
        interfaces: Vec<DemuxInterface>,
        // The JSON carries the counters under each interface.
        #[serde(skip)]
        counters: Volatile<Vec<InterfaceCounter>>,
    }
}

impl Show for Objects {
    type Arguments = ShowArguments;
    type Report = Demux;

    fn show<M: McControl, K: KernelControl>(
        mc: &M,
        _kernel: &K,
        arguments: &ShowArguments,
        root: &str,
        _config: &Path,
    ) -> Result<Demux, Failure> {
        Demux::read(mc, arguments.object, root)
    }
}

impl ReadBack for Objects {
    const FAMILY: Family = FAMILY;
    type Report = Demux;

    fn read_back<M: McControl + WireRead, K: KernelControl>(
        mc: &M,
        _kernel: &K,
        object: Identity,
        root: &str,
        _config: &Path,
    ) -> Result<Option<Demux>, Failure> {
        Demux::read(mc, object, root).map(Some)
    }
}

impl Demux {
    /// The demultiplexer `id`, read from `mc` under the root container `root`.
    ///
    /// # Errors
    /// Propagates a backend read error, and refuses an object no container holds.
    pub(crate) fn read<M: McControl>(mc: &M, id: Identity, root: &str) -> Result<Self, Failure> {
        let (holder, row) = verbs::held(mc, id, root)?;
        let detail = mc.observe_dpdmux(holder.unwrap_or(DprcId::ROOT), id.object)?;
        let interfaces: Vec<DemuxInterface> = detail
            .ifaces
            .into_iter()
            .map(|(index, read)| DemuxInterface {
                interface: format!("{}.{index}", id.object),
                connection: JsonOnly(match read.face {
                    DpswIfFace::Connected(_) => Some(Connection::Connected),
                    DpswIfFace::Disconnected => Some(Connection::Disconnected),
                    DpswIfFace::Unobservable => None,
                }),
                endpoint: match read.face {
                    DpswIfFace::Connected(peer) => Some(Maybe(Some(peer.to_string()))),
                    DpswIfFace::Disconnected => Some(Maybe(None)),
                    DpswIfFace::Unobservable => None,
                },
                link: read.link.map(SwitchLink),
                max_frame_length: read.max_frame_length,
                counters: JsonOnly(Volatile(
                    read.counters
                        .rows()
                        .iter()
                        .map(|(counter, value)| Counter {
                            counter: counter.clone(),
                            value: match value {
                                DpswCounterRead::Known(value) => Some(*value),
                                DpswCounterRead::Unread => None,
                            },
                        })
                        .collect(),
                )),
            })
            .collect();
        let counters = interfaces
            .iter()
            .flat_map(|interface| {
                interface
                    .counters
                    .0
                    .0
                    .iter()
                    .map(|counter| InterfaceCounter {
                        interface: interface.interface.clone(),
                        counter: counter.counter.clone(),
                        value: counter.value,
                    })
            })
            .collect();
        let label = row.label.as_str();
        Ok(Self {
            id,
            container: verbs::container_text(holder, root),
            label: Maybe((!label.is_empty()).then(|| Label(label.into()))),
            plugged: row.plugged,
            method: detail
                .method
                .map(|method| method.name().to_ascii_lowercase()),
            manip: detail.manip.map(|manip| manip.to_ascii_lowercase()),
            num_ifs: detail.num_ifs,
            default_if: detail.default_if,
            mem_size: detail.mem_size,
            max_dmat_entries: detail.max_dmat_entries,
            max_mc_groups: detail.max_mc_groups,
            max_vlan_ids: detail.max_vlan_ids,
            custom_key_size: detail.custom_key_size,
            options: detail.options.as_ref().map(ObjectOptions::dpdmux),
            interfaces,
            counters: Volatile(counters),
        })
    }
}

#[cfg(test)]
mod tests {
    use dpaa2_api::core::model::ObjectRef;

    use super::super::super::identity::Identity;
    use super::super::super::verbs::{Counter, InterfaceCounter};
    use super::{Demux, DemuxInterface, FAMILY};
    use crate::report::cell::{Connection, Maybe};
    use crate::report::{JsonOnly, Volatile};

    /// dpdmux.1 with `frames` on the one counter of its uplink, connected to `peer` when one is
    /// given.
    fn demux(frames: u64, peer: Option<&str>) -> Demux {
        let connection = peer.map_or(Connection::Disconnected, |_| Connection::Connected);
        Demux {
            id: Identity::of(ObjectRef::new(FAMILY, 1)),
            container: "dprc.1".to_owned(),
            label: Maybe(None),
            plugged: true,
            method: None,
            manip: None,
            num_ifs: Some(1),
            default_if: None,
            mem_size: None,
            max_dmat_entries: None,
            max_mc_groups: None,
            max_vlan_ids: None,
            custom_key_size: None,
            options: None,
            interfaces: vec![DemuxInterface {
                interface: "dpdmux.1.0".to_owned(),
                connection: JsonOnly(Some(connection)),
                endpoint: Some(Maybe(peer.map(str::to_owned))),
                link: None,
                max_frame_length: None,
                counters: JsonOnly(Volatile(vec![Counter {
                    counter: "frames".to_owned(),
                    value: Some(frames),
                }])),
            }],
            counters: Volatile(vec![InterfaceCounter {
                interface: "dpdmux.1.0".to_owned(),
                counter: "frames".to_owned(),
                value: Some(frames),
            }]),
        }
    }

    #[test]
    fn a_demux_whose_counters_alone_moved_is_unchanged() {
        assert_eq!(demux(1, Some("dpmac.1")), demux(2, Some("dpmac.1")));
        assert_ne!(demux(1, Some("dpmac.1")), demux(1, None));
    }
}
