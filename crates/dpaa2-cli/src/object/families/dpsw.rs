//! `dpaa2ctl object dpsw`: the switches of the board (nested-cli task 5.1; nested-cli task 5.6).

use std::path::Path;

use dpaa2_api::contract::{DpswIfFace, KernelControl, McControl, WireRead};
use dpaa2_api::core::family::Family;
use dpaa2_api::core::model::DprcId;
use dpaa2_api::families::dpsw::{
    DpswCounterRead, FdbAgingTime, MaxFdbEntries, MaxFdbMcGroups, MaxFdbs, MaxVlans, NumIfs,
};

use super::super::identity::{self, Identity};
use super::super::verbs::{
    self, Counter, InterfaceCounter, List, ListArguments, ObjectList, ReadBack, Show,
};
use crate::error::report::Failure;
use crate::report::cell::{
    Connection, Label, Maybe, ObjectOptions, SwitchLink, Taildrop, snake_case,
};
use crate::report::{JsonOnly, Volatile};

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
    #[arg(value_name = "OBJECT", value_parser = identity::of(FAMILY))]
    object: Identity,
}

crate::report::report! {
    /// One switch interface: its peer, link, taildrop, largest frame and counters; `unknown`
    /// where the board printed no line, `-` where nothing applies.
    #[derive(PartialEq)]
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
        counters: JsonOnly<Volatile<Vec<Counter>>>,
    }
    /// One switch: where it is held, its label, whether it is plugged, its attributes, its
    /// interfaces and their counters; `unknown` where the board printed no line.
    #[derive(PartialEq)]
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
        counters: Volatile<Vec<InterfaceCounter>>,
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
        Switch::read(mc, arguments.object, root)
    }
}

impl ReadBack for Objects {
    const FAMILY: Family = FAMILY;
    type Report = Switch;

    fn read_back<M: McControl + WireRead, K: KernelControl>(
        mc: &M,
        _kernel: &K,
        object: Identity,
        root: &str,
        _config: &Path,
    ) -> Result<Option<Switch>, Failure> {
        Switch::read(mc, object, root).map(Some)
    }
}

impl Switch {
    /// The switch `id`, read from `mc` under the root container `root`.
    ///
    /// # Errors
    /// Propagates a backend read error, and refuses an object no container holds.
    pub(crate) fn read<M: McControl>(mc: &M, id: Identity, root: &str) -> Result<Self, Failure> {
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
                }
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
            counters: Volatile(counters),
        })
    }
}

#[cfg(test)]
mod tests {
    use dpaa2_api::core::model::ObjectRef;

    use super::super::super::identity::Identity;
    use super::super::super::verbs::{Counter, InterfaceCounter};
    use super::{FAMILY, Switch, SwitchInterface};
    use crate::report::cell::{Connection, Maybe};
    use crate::report::{JsonOnly, Volatile};

    /// dpsw.1 with `frames` on the one counter of its interface, connected to `peer` when one
    /// is given.
    fn switch(frames: u64, peer: Option<&str>) -> Switch {
        let connection = peer.map_or(Connection::Disconnected, |_| Connection::Connected);
        Switch {
            id: Identity::of(ObjectRef::new(FAMILY, 1)),
            container: "dprc.1".to_owned(),
            label: Maybe(None),
            plugged: true,
            num_ifs: Some(1),
            max_vlans: None,
            max_fdbs: None,
            max_fdb_entries: None,
            fdb_aging_time: None,
            max_fdb_mc_groups: None,
            component_type: None,
            flooding_cfg: None,
            broadcast_cfg: None,
            mem_size: None,
            options: None,
            interfaces: vec![SwitchInterface {
                interface: "dpsw.1.0".to_owned(),
                connection: JsonOnly(Some(connection)),
                endpoint: Some(Maybe(peer.map(str::to_owned))),
                link: None,
                taildrop: None,
                taildrop_threshold: None,
                taildrop_units: None,
                max_frame_length: None,
                counters: JsonOnly(Volatile(vec![Counter {
                    counter: "frames".to_owned(),
                    value: Some(frames),
                }])),
            }],
            counters: Volatile(vec![InterfaceCounter {
                interface: "dpsw.1.0".to_owned(),
                counter: "frames".to_owned(),
                value: Some(frames),
            }]),
        }
    }

    #[test]
    fn a_switch_whose_counters_alone_moved_is_unchanged() {
        assert_eq!(switch(1, Some("dpni.1")), switch(2, Some("dpni.1")));
        assert_ne!(switch(1, Some("dpni.1")), switch(1, None));
    }
}
