//! `dpaa2ctl object dpdmux`: the demultiplexers of the board (nested-cli task 5.1; nested-cli task 5.7).

use std::path::Path;

use dpaa2_api::contract::{DpswIfFace, KernelControl, McControl};
use dpaa2_api::core::family::Family;
use dpaa2_api::core::model::DprcId;
use dpaa2_api::families::dpsw::DpswCounterRead;

use super::super::identity::{self, Identity};
use super::super::verbs::{self, Counter, InterfaceCounter, List, ListArguments, ObjectList, Show};
use crate::error::report::Failure;
use crate::report::JsonOnly;
use crate::report::cell::{Connection, Label, Maybe, ObjectOptions, SwitchLink};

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
    /// The demultiplexer to show.
    #[arg(
        value_name = "OBJECT",
        value_parser = identity::of(FAMILY),
        help = "The demultiplexer to show, written dpdmux.N"
    )]
    object: Identity,
}

crate::report::report! {
    /// One demultiplexer interface: its peer, link, largest frame and counters; `unknown` where
    /// the board printed no line, `-` where nothing applies. Interface 0 is the uplink.
    record DemuxInterface {
        interface: String,
        connection: JsonOnly<Option<Connection>>,
        endpoint: Option<Maybe<String>>,
        link: Option<SwitchLink>,
        max_frame_length: Option<u32>,
        counters: JsonOnly<Vec<Counter>>,
    }
    /// One demultiplexer: where it is held, its label, whether it is plugged, its attributes,
    /// its interfaces and their counters; `unknown` where the board printed no line.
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
        counters: Vec<InterfaceCounter>,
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
        let id = arguments.object;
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
                counters: JsonOnly(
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
                ),
            })
            .collect();
        let counters = interfaces
            .iter()
            .flat_map(|interface| {
                interface.counters.0.iter().map(|counter| InterfaceCounter {
                    interface: interface.interface.clone(),
                    counter: counter.counter.clone(),
                    value: counter.value,
                })
            })
            .collect();
        let label = row.label.as_str();
        Ok(Demux {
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
            counters,
        })
    }
}
