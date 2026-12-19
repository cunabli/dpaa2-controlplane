//! `dpaa2ctl object dpsw`: the switches of the board (nested-cli task 5.1; nested-cli task 5.6).

use std::path::Path;

use dpaa2_api::contract::{DpswIfFace, KernelControl, McControl};
use dpaa2_api::core::family::Family;
use dpaa2_api::core::model::DprcId;
use dpaa2_api::families::dpsw::{
    DpswCounterRead, FdbAgingTime, MaxFdbEntries, MaxFdbMcGroups, MaxFdbs, MaxVlans, NumIfs,
};

use super::super::identity::{self, Identity};
use super::super::verbs::{self, List, ListArguments, ObjectList, Show};
use crate::error::report::Failure;
use crate::report::JsonOnly;
use crate::report::cell::{
    Connection, Label, Maybe, ObjectOptions, SwitchLink, Taildrop, snake_case,
};

/// The family this module reads.
pub(crate) const FAMILY: Family = Family::Dpsw;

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
    /// The switch to show.
    #[arg(
        value_name = "OBJECT",
        value_parser = identity::of(FAMILY),
        help = "The switch to show, written dpsw.N"
    )]
    object: Identity,
}

crate::report::report! {
    /// One counter of an interface, under the board's own name for it.
    record Counter {
        counter: String,
        value: Option<u64>,
    }
    /// One switch interface: its peer, link, taildrop, largest frame and counters; `unknown`
    /// where the board printed no line, `-` where nothing applies.
    record SwitchInterface {
        interface: String,
        connection: JsonOnly<Option<Connection>>,
        endpoint: Option<Maybe<String>>,
        link: Option<SwitchLink>,
        taildrop: Option<Taildrop>,
        #[serde(skip)]
        taildrop_threshold: Option<u32>,
        #[serde(skip)]
        taildrop_units: Option<String>,
        max_frame_length: Option<u32>,
        counters: JsonOnly<Vec<Counter>>,
    }
    /// One counter of one interface, a row of the table form only.
    record InterfaceCounter {
        interface: String,
        counter: String,
        value: Option<u64>,
    }
    /// One switch: where it is held, its label, whether it is plugged, its attributes, its
    /// interfaces and their counters; `unknown` where the board printed no line.
    show Switch("dpsw", 1) {
        #[serde(flatten)]
        id: Identity,
        container: String,
        label: Maybe<Label>,
        plugged: bool,
        num_ifs: Option<u16>,
        max_vlans: Option<u16>,
        max_fdbs: Option<u16>,
        max_fdb_entries: Option<u16>,
        fdb_aging_time: Option<u16>,
        max_fdb_mc_groups: Option<u16>,
        component_type: Option<String>,
        flooding_cfg: Option<String>,
        broadcast_cfg: Option<String>,
        mem_size: Option<u16>,
        options: Option<ObjectOptions>,
        interfaces: Vec<SwitchInterface>,
        // The JSON carries the counters under each interface.
        #[serde(skip)]
        counters: Vec<InterfaceCounter>,
    }
}

impl Show for Objects {
    type Arguments = ShowArguments;
    type Report = Switch;

    fn show<M: McControl, K: KernelControl>(
        mc: &M,
        _kernel: &K,
        arguments: &ShowArguments,
        root: &str,
        _config: &Path,
    ) -> Result<Switch, Failure> {
        let id = arguments.object;
        let (holder, row) = verbs::held(mc, id, root)?;
        let detail = mc.observe_dpsw(holder.unwrap_or(DprcId::ROOT), id.object)?;
        let interfaces: Vec<SwitchInterface> = detail
            .ifaces
            .into_iter()
            .map(|(index, read)| {
                let taildrop = read.taildrop.map(|taildrop| Taildrop {
                    enabled: taildrop.enabled,
                    threshold: taildrop.threshold,
                    units: taildrop.units.to_lowercase(),
                });
                SwitchInterface {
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
                    taildrop_threshold: taildrop.as_ref().map(|taildrop| taildrop.threshold),
                    taildrop_units: taildrop.as_ref().map(|taildrop| taildrop.units.clone()),
                    taildrop,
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
                }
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
        Ok(Switch {
            id,
            container: verbs::container_text(holder, root),
            label: Maybe((!label.is_empty()).then(|| Label(label.into()))),
            plugged: row.plugged,
            num_ifs: detail.num_ifs.map(NumIfs::get),
            max_vlans: detail.max_vlans.map(MaxVlans::get),
            max_fdbs: detail.max_fdbs.map(MaxFdbs::get),
            max_fdb_entries: detail.max_fdb_entries.map(MaxFdbEntries::get),
            fdb_aging_time: detail.fdb_aging_time.map(FdbAgingTime::get),
            max_fdb_mc_groups: detail.max_fdb_mc_groups.map(MaxFdbMcGroups::get),
            component_type: detail.component_type.map(|value| snake_case(value.name())),
            flooding_cfg: detail.flooding_cfg.map(|value| snake_case(value.name())),
            broadcast_cfg: detail.broadcast_cfg.map(|value| snake_case(value.name())),
            mem_size: detail.mem_size,
            options: detail.options.as_ref().map(ObjectOptions::dpsw),
            interfaces,
            counters,
        })
    }
}
