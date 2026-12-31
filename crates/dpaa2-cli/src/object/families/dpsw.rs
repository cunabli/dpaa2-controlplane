//! `dpaa2ctl object dpsw`: the switches of the board (nested-cli task 5.1; nested-cli task 5.6),
//! and the verbs that create, destroy, label, connect, disconnect and unbind them
//! (object-mutations task 3.3).

use std::collections::BTreeSet;
use std::path::Path;

use clap::builder::PossibleValuesParser;
use dpaa2_api::contract::{DpswIfFace, KernelControl, McControl, WireRead};
use dpaa2_api::core::family::Family;
use dpaa2_api::core::model::DprcId;
use dpaa2_api::core::types::ConstructName;
use dpaa2_api::families::dpsw::{
    ComponentType, DpswCfg, DpswCounterRead, DpswOpt, FdbAgingTime, MaxFdbEntries, MaxFdbMcGroups,
    MaxFdbs, MaxVlans, NumIfs,
};
use dpaa2_tools::orchestration::mutation::CreateOperands;
use dpaa2_tools::orchestration::mutation::families::dpsw::{
    ConnectOperands, DisconnectOperands, InterfaceCount, SwitchCreate,
    SwitchInterface as Interface, Switches, UnbindOperands,
};

use super::super::identity::{self, Identity};
use super::super::options::{OptionWords, mask};
use super::super::verbs::{
    self, Checked, Connect, Counter, Create, CrossChecked, Disconnect, InterfaceCounter, List,
    ListArguments, ObjectList, ReadBack, Show, Unbind, lifecycle_verbs, object_arguments, ranged,
};
use crate::error::report::Failure;
use crate::help;
use crate::report::cell::{
    Connection, Driver, Label, Maybe, ObjectOptions, SwitchLink, Taildrop, snake_case,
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

object_arguments!();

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
    /// One switch: where it is held, its label, whether it is plugged, the driver that holds
    /// it, its attributes, its interfaces and their counters; `unknown` where the board printed
    /// no line.
    #[derive(PartialEq)]
    show Switch("dpsw", 1) {
        #[serde(flatten)]
        id: Identity,
        container: String,
        label: Maybe<Label>,
        plugged: bool,
        driver: Maybe<Driver>,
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
    type Arguments = ObjectArguments;
    type Report = Switch;

    fn show<M: McControl, K: KernelControl>(
        mc: &M,
        kernel: &K,
        arguments: &ObjectArguments,
        root: &str,
        _config: &Path,
    ) -> Result<Switch, Failure> {
        Switch::read(mc, kernel, arguments.object, root)
    }
}

impl ReadBack for Objects {
    const FAMILY: Family = FAMILY;
    type Report = Switch;

    fn read_back<M: McControl + WireRead, K: KernelControl>(
        mc: &M,
        kernel: &K,
        object: Identity,
        root: &str,
        _config: &Path,
    ) -> Result<Option<Switch>, Failure> {
        Switch::read(mc, kernel, object, root).map(Some)
    }
}

/// The catalogue path of `create`, which holds why a create value is refused.
const CREATE_PATH: &str = "object dpsw create";

/// The VLAN component type `create` gives a switch. A variant's doc is for the code; its help
/// lives in the help catalogue.
#[derive(clap::ValueEnum, Clone, Copy, Debug)]
pub(crate) enum ComponentTypeChoice {
    /// A customer-VLAN bridge component.
    #[value(help = None)]
    CVlan,
    /// A service-VLAN bridge component.
    #[value(help = None)]
    SVlan,
}

// The arguments of `create`: the label of the switch, where it goes, its interface count, and
// its create attributes, each taking the engine's value when omitted.
#[derive(clap::Args, Debug)]
pub(crate) struct CreateArguments {
    #[arg(long)]
    label: ConstructName,
    #[arg(long, value_name = "CONTAINER", value_parser = identity::of(Family::Dprc))]
    container: Option<Identity>,
    #[arg(long, value_parser = ranged(CREATE_PATH, "num-ifs", InterfaceCount::new, InterfaceCount::HI))]
    num_ifs: InterfaceCount,
    #[arg(
        long,
        value_name = "LIST",
        action = clap::ArgAction::Set,
        hide_possible_values = true,
        value_delimiter = ',',
        value_parser = PossibleValuesParser::new(
            BTreeSet::<DpswOpt>::words().iter().map(String::as_str)
        )
    )]
    options: Vec<String>,
    #[arg(long, value_parser = ranged(CREATE_PATH, "max-vlans", MaxVlans::new, MaxVlans::HI))]
    max_vlans: Option<MaxVlans>,
    #[arg(long, value_parser = ranged(CREATE_PATH, "max-fdbs", MaxFdbs::new, MaxFdbs::HI))]
    max_fdbs: Option<MaxFdbs>,
    #[arg(long, value_parser = ranged(CREATE_PATH, "max-fdb-entries", MaxFdbEntries::new, MaxFdbEntries::HI))]
    max_fdb_entries: Option<MaxFdbEntries>,
    #[arg(long, value_parser = ranged(CREATE_PATH, "fdb-aging-time", FdbAgingTime::new, FdbAgingTime::HI))]
    fdb_aging_time: Option<FdbAgingTime>,
    #[arg(long, value_parser = ranged(CREATE_PATH, "max-fdb-mc-groups", MaxFdbMcGroups::new, MaxFdbMcGroups::HI))]
    max_fdb_mc_groups: Option<MaxFdbMcGroups>,
    #[arg(long, value_enum)]
    component_type: Option<ComponentTypeChoice>,
}

impl CrossChecked for CreateArguments {
    fn check(&self) -> Result<(), String> {
        let interfaces = self.num_ifs.get();
        match self.max_fdbs {
            Some(tables) if tables.get() < interfaces => {
                let slots = [
                    ("tables", tables.get().to_string()),
                    ("interfaces", interfaces.to_string()),
                ];
                Err(help::invalid(CREATE_PATH, None, "tables", &slots))
            }
            _ => Ok(()),
        }
    }
}

impl Create for Objects {
    type Arguments = Checked<CreateArguments>;
    type Library = Switches;

    fn operands(arguments: &Checked<CreateArguments>) -> Result<CreateOperands<DpswCfg>, Failure> {
        let Checked(arguments) = arguments;
        let values = SwitchCreate {
            num_ifs: arguments.num_ifs,
            options: mask::<BTreeSet<DpswOpt>>(&arguments.options),
            max_vlans: arguments.max_vlans,
            max_fdbs: arguments.max_fdbs,
            max_fdb_entries: arguments.max_fdb_entries,
            fdb_aging_time: arguments.fdb_aging_time,
            max_fdb_mc_groups: arguments.max_fdb_mc_groups,
            component_type: arguments.component_type.map(|choice| match choice {
                ComponentTypeChoice::CVlan => ComponentType::CVlan,
                ComponentTypeChoice::SVlan => ComponentType::SVlan,
            }),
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

lifecycle_verbs!(Switches);

/// The parser of a switch interface, `dpsw.N.I`, for the positional of the command at catalogue
/// path `path`, which holds why one is refused; clap reports its refusal as a usage error.
fn interface(path: &'static str) -> impl Fn(&str) -> Result<Interface, String> + Clone {
    move |text: &str| {
        let identity = Identity::parse(text)?;
        let own = identity.object.family();
        if own != FAMILY {
            let slots = [
                ("object", identity.object.to_string()),
                ("own", own.to_string()),
            ];
            return Err(help::invalid(path, Some("interface"), "family", &slots));
        }
        let Some(index) = identity.interface else {
            let slots = [("value", text.to_owned())];
            return Err(help::invalid(path, Some("interface"), "index", &slots));
        };
        Ok(Interface {
            switch: identity.object.ordinal(),
            interface: index,
        })
    }
}

// The arguments of `connect`: the switch interface, the interface or port it connects to, and
// whether a network interface peer is plugged first.
#[derive(clap::Args, Debug)]
pub(crate) struct ConnectArguments {
    #[arg(value_name = "INTERFACE", value_parser = interface("object dpsw connect"))]
    interface: Interface,
    #[arg(value_name = "PEER", value_parser = verbs::peer("object dpsw connect"))]
    peer: Identity,
    #[arg(long)]
    plug: Option<bool>,
}

impl Connect for Objects {
    type Arguments = ConnectArguments;
    type Library = Switches;

    fn operands(arguments: &ConnectArguments) -> Result<ConnectOperands, Failure> {
        Ok(ConnectOperands {
            interface: arguments.interface,
            peer: verbs::peer_of(arguments.peer),
            plug: arguments.plug.unwrap_or(true),
        })
    }
}

// The arguments of `disconnect`: the switch interface whose connection is broken.
#[derive(clap::Args, Debug)]
pub(crate) struct DisconnectArguments {
    #[arg(value_name = "INTERFACE", value_parser = interface("object dpsw disconnect"))]
    interface: Interface,
}

impl Disconnect for Objects {
    type Arguments = DisconnectArguments;
    type Library = Switches;

    fn operands(arguments: &DisconnectArguments) -> Result<DisconnectOperands, Failure> {
        Ok(DisconnectOperands {
            interface: arguments.interface,
        })
    }
}

impl Unbind for Objects {
    type Arguments = ObjectArguments;
    type Library = Switches;

    fn operands(arguments: &ObjectArguments) -> Result<UnbindOperands, Failure> {
        Ok(UnbindOperands {
            switch: arguments.object.object,
        })
    }
}

impl Switch {
    /// The switch `id`, read from `mc` and its host `kernel` under the root container `root`.
    ///
    /// # Errors
    /// Propagates a backend read error, and refuses an object no container holds.
    pub(crate) fn read<M: McControl, K: KernelControl>(
        mc: &M,
        kernel: &K,
        id: Identity,
        root: &str,
    ) -> Result<Self, Failure> {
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
            driver: Maybe(kernel.driver_of(&id.object)?.map(Driver)),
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
            driver: Maybe(None),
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
