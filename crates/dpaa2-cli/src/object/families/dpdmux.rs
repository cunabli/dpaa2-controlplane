//! `dpaa2ctl object dpdmux`: the demultiplexers of the board (nested-cli task 5.1; nested-cli task 5.7),
//! and the verbs that create, destroy, label, connect, disconnect and unbind them
//! (object-mutations task 3.4).

use std::path::Path;

use dpaa2_api::contract::{DpswIfFace, KernelControl, McControl, WireRead};
use dpaa2_api::core::family::Family;
use dpaa2_api::core::model::DprcId;
use dpaa2_api::core::types::ConstructName;
use dpaa2_api::families::dpdmux::{DpdmuxCfg, KERNEL_CFG, Method};
use dpaa2_api::families::dpsw::DpswCounterRead;
use dpaa2_tools::orchestration::mutation::CreateOperands;
use dpaa2_tools::orchestration::mutation::families::dpdmux::{
    DefaultInterface, DemuxCreate, Demuxes, DownlinkCount, MaxDmatEntries, MaxMcGroups,
};
use dpaa2_tools::orchestration::run::Run;

use super::super::identity::{self, Identity};
use super::super::verbs::{
    self, Checked, Counter, Create, CrossChecked, InterfaceCounter, List, ListArguments,
    ObjectList, ReadBack, Show, interface_verbs, library_default, lifecycle_verbs,
    object_arguments, ranged,
};
use crate::error::report::Failure;
use crate::help;
use crate::report::cell::{Connection, Driver, Label, Maybe, ObjectOptions, SwitchLink};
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

object_arguments!();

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
    /// One demultiplexer: where it is held, its label, whether it is plugged, the driver that
    /// holds it, its attributes, its interfaces and their counters; `unknown` where the board
    /// printed no line.
    #[derive(PartialEq)]
    show Demux("dpdmux", 1) {
        #[serde(flatten)]
        id: Identity,
        container: String,
        label: Maybe<Label>,
        plugged: bool,
        driver: Maybe<Driver>,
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
    type Arguments = ObjectArguments;
    type Report = Demux;

    fn show<M: McControl, K: KernelControl>(
        run: &Run<M, K>,
        arguments: &ObjectArguments,
        root: &str,
        _config: &Path,
    ) -> Result<Demux, Failure> {
        Demux::read(run, arguments.object, root)
    }
}

impl ReadBack for Objects {
    const FAMILY: Family = FAMILY;
    type Report = Demux;

    fn read_back<M: McControl + WireRead, K: KernelControl>(
        run: &Run<M, K>,
        object: Identity,
        root: &str,
        _config: &Path,
    ) -> Result<Option<Demux>, Failure> {
        Demux::read(run, object, root).map(Some)
    }
}

/// The catalogue path of `create`, which holds why a create value is refused.
const CREATE_PATH: &str = "object dpdmux create";

/// How `create` steers frames to a downlink. A variant's doc is for the code; its help lives in
/// the help catalogue.
#[derive(clap::ValueEnum, Clone, Copy, Debug)]
pub(crate) enum MethodChoice {
    /// No steering.
    #[value(help = None)]
    None,
    /// By destination MAC address.
    #[value(help = None)]
    Mac,
    /// By customer VLAN.
    #[value(help = None)]
    CVlan,
    /// By customer VLAN and MAC address.
    #[value(help = None)]
    CVlanMac,
    /// By a custom key.
    #[value(help = None)]
    Custom,
}

// The arguments of `create`: the label of the demux, where it goes, its method, its downlink
// count, and its create attributes, each defaulting to the library's.
#[derive(clap::Args, Debug)]
pub(crate) struct CreateArguments {
    #[arg(long)]
    label: ConstructName,
    #[arg(long, value_name = "CONTAINER", value_parser = identity::of(Family::Dprc))]
    container: Option<Identity>,
    #[arg(long, value_enum)]
    method: MethodChoice,
    #[arg(long, value_parser = ranged(CREATE_PATH, "num-ifs", DownlinkCount::new, DownlinkCount::HI))]
    num_ifs: DownlinkCount,
    #[arg(
        long,
        value_parser = ranged(CREATE_PATH, "default-if", DefaultInterface::new, DefaultInterface::HI),
        default_value_t = library_default(DefaultInterface::new, KERNEL_CFG.default_if)
    )]
    default_if: DefaultInterface,
    #[arg(
        long,
        value_parser = ranged(CREATE_PATH, "max-dmat-entries", MaxDmatEntries::new, MaxDmatEntries::HI),
        default_value_t = library_default(MaxDmatEntries::new, KERNEL_CFG.max_dmat_entries)
    )]
    max_dmat_entries: MaxDmatEntries,
    #[arg(
        long,
        value_parser = ranged(CREATE_PATH, "max-mc-groups", MaxMcGroups::new, MaxMcGroups::HI),
        default_value_t = library_default(MaxMcGroups::new, KERNEL_CFG.max_mc_groups)
    )]
    max_mc_groups: MaxMcGroups,
}

impl CrossChecked for CreateArguments {
    fn check(&self) -> Result<(), String> {
        let downlinks = self.num_ifs.get();
        let default = self.default_if.get();
        if default > downlinks {
            let slots = [
                ("default", default.to_string()),
                ("downlinks", downlinks.to_string()),
            ];
            return Err(help::invalid(CREATE_PATH, None, "default", &slots));
        }
        Ok(())
    }
}

impl Create for Objects {
    type Arguments = Checked<CreateArguments>;
    type Library = Demuxes;

    fn operands(
        arguments: &Checked<CreateArguments>,
    ) -> Result<CreateOperands<DpdmuxCfg>, Failure> {
        let Checked(arguments) = arguments;
        let values = DemuxCreate {
            method: match arguments.method {
                MethodChoice::None => Method::None,
                MethodChoice::Mac => Method::Mac,
                MethodChoice::CVlan => Method::CVlan,
                MethodChoice::CVlanMac => Method::CVlanMac,
                MethodChoice::Custom => Method::Custom,
            },
            num_ifs: arguments.num_ifs,
            default_if: Some(arguments.default_if),
            max_dmat_entries: Some(arguments.max_dmat_entries),
            max_mc_groups: Some(arguments.max_mc_groups),
        };
        Ok(CreateOperands {
            container: arguments
                .container
                .map(|container| DprcId::new(container.object.ordinal())),
            label: arguments.label.clone(),
            configuration: values.configuration()?,
        })
    }
}

lifecycle_verbs!(Demuxes);
interface_verbs!(Demuxes: "object dpdmux connect", "object dpdmux disconnect");

impl Demux {
    /// The demultiplexer `id`, read on the run `run` under the root container
    /// `root`.
    ///
    /// # Errors
    /// Propagates a backend read error, and refuses an object no container holds.
    pub(crate) fn read<M: McControl, K: KernelControl>(
        run: &Run<M, K>,
        id: Identity,
        root: &str,
    ) -> Result<Self, Failure> {
        let (mc, kernel) = (run.mc(), run.kernel());
        let (holder, row) = verbs::held(mc, id, root)?;
        let detail = mc.observe_dpdmux(holder.unwrap_or(run.root()), id.object)?;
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
            driver: Maybe(kernel.driver_of(&id.object)?.map(Driver)),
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
            driver: Maybe(None),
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
