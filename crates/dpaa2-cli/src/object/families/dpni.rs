//! `dpaa2ctl object dpni`: the network interfaces of the board (nested-cli task 5.1;
//! nested-cli task 5.2), and the verbs that create and destroy them (object-mutations task 2.1),
//! connect and disconnect them (object-mutations task 2.2), and set them and bind and unbind
//! them (object-mutations task 2.3).

use std::path::Path;
use std::sync::LazyLock;

use clap::builder::PossibleValuesParser;
use dpaa2_api::contract::{KernelControl, McControl, WireRead};
use dpaa2_api::core::error::Error;
use dpaa2_api::core::family::Family;
use dpaa2_api::core::model::{DpmacId, DpniId, DprcId, MacAddr};
use dpaa2_api::core::types::ConstructName;
use dpaa2_api::families::dpni::{
    DistKeySize, DpniCfg, DpniObservation, DpniOpt, FsEntries, MacFilterEntries, NumCeetmCh,
    NumCgs, NumOpr, NumQueues, NumTcs, OptionMask, QosEntries, RawEscape, VlanFilterEntries,
};
use dpaa2_tools::orchestration::mutation::families::dpni::{
    BindOperands, ConfigOperands, ConnectOperands, CreateOperands, DestroyOperands,
    DisconnectOperands, NetworkInterfaces, Peer, UnbindOperands,
};

use super::super::identity::{self, Identity};
use super::super::verbs::{
    self, Bind, Config, Connect, Create, Destroy, Disconnect, List, ListArguments, ObjectList,
    ReadBack, Show, Unbind,
};
use crate::error::report::Failure;
use crate::help;
use crate::report::cell::{
    Connection, Driver, InterfaceName, Label, Link, MacAddress, Maybe, ObjectOptions, snake_case,
};

/// The family this module reads.
pub(crate) const FAMILY: Family = Family::Dpni;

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
pub(crate) struct ObjectArguments {
    #[arg(value_name = "OBJECT", value_parser = identity::of(FAMILY))]
    object: Identity,
}

crate::report::report! {
    /// The attributes the board reports of a network interface.
    #[derive(PartialEq)]
    record Attributes {
        options: ObjectOptions,
        num_queues: u16,
        num_tcs: u16,
        mac_filter_entries: u16,
        vlan_filter_entries: u16,
        qos_entries: u16,
        fs_entries: u16,
        num_cgs: u16,
        dist_key_size: Option<u16>,
        num_ceetm_ch: u16,
        num_opr: u16,
    }
    /// One network interface: where it is held, whether it is plugged, its peer and link, the kernel's view of it and
    /// its attributes; `unknown` where the board reports no MAC or attributes, `-` where nothing
    /// applies.
    #[derive(PartialEq)]
    show NetworkInterface("dpni", 1) {
        #[serde(flatten)]
        id: Identity,
        container: String,
        label: Maybe<Label>,
        plugged: bool,
        mac: Option<MacAddress>,
        connection: Connection,
        peer: Maybe<String>,
        link: Link,
        driver: Maybe<Driver>,
        interface: Maybe<InterfaceName>,
        attributes: Option<Attributes>,
    }
}

impl Attributes {
    fn of(observed: &DpniObservation) -> Self {
        Self {
            options: ObjectOptions::dpni(&observed.options),
            num_queues: observed.num_queues.get(),
            num_tcs: observed.num_tcs.get(),
            mac_filter_entries: observed.mac_filter_entries.get(),
            vlan_filter_entries: observed.vlan_filter_entries.get(),
            qos_entries: observed.qos_entries.get(),
            fs_entries: observed.fs_entries.get(),
            num_cgs: observed.num_cgs.get(),
            // The board never reports the key size back, so it is always unknown.
            dist_key_size: None,
            num_ceetm_ch: observed.num_ceetm_ch.get(),
            num_opr: observed.num_opr.get(),
        }
    }
}

impl Show for Objects {
    type Arguments = ObjectArguments;
    type Report = NetworkInterface;

    fn show<M: McControl, K: KernelControl>(
        mc: &M,
        kernel: &K,
        arguments: &ObjectArguments,
        root: &str,
        _config: &Path,
    ) -> Result<NetworkInterface, Failure> {
        NetworkInterface::read(mc, kernel, arguments.object, root)
    }
}

impl ReadBack for Objects {
    const FAMILY: Family = FAMILY;
    type Report = NetworkInterface;

    fn read_back<M: McControl + WireRead, K: KernelControl>(
        mc: &M,
        kernel: &K,
        object: Identity,
        root: &str,
        _config: &Path,
    ) -> Result<Option<NetworkInterface>, Failure> {
        NetworkInterface::read(mc, kernel, object, root).map(Some)
    }
}

/// The catalogue path of `create`, which holds why a create number is refused.
const CREATE_PATH: &str = "object dpni create";

/// The raw bits `--options` accepts.
const ESCAPES: [RawEscape; 2] = [RawEscape::PfdrInPeb, RawEscape::HasReplication];

/// A raw bit as the report prints it.
fn escape_word(escape: RawEscape) -> String {
    format!("{:#x}", escape.raw_value())
}

/// Each word `--options` accepts, as the report prints it: the named flags, then the raw bits.
static OPTION_WORDS: LazyLock<Vec<String>> = LazyLock::new(|| {
    DpniOpt::MC_VOCABULARY
        .into_iter()
        .map(|flag| snake_case(flag.name()))
        .chain(ESCAPES.into_iter().map(escape_word))
        .collect()
});

/// The mask of the accepted `words`.
fn option_mask(words: &[String]) -> OptionMask {
    let mut mask = OptionMask::empty();
    for flag in DpniOpt::MC_VOCABULARY {
        if words.contains(&snake_case(flag.name())) {
            mask = mask.with_flag(flag);
        }
    }
    for escape in ESCAPES {
        if words.contains(&escape_word(escape)) {
            mask = mask.with_escape(escape);
        }
    }
    mask
}

/// The parser of the create number `option`, which takes only what the library's range type
/// `new` takes; `high` is the type's upper bound. Each refusal is a catalogue sentence.
fn ranged<T>(
    option: &'static str,
    new: fn(u16) -> Result<T, Error>,
    high: u16,
) -> impl Fn(&str) -> Result<T, String> + Clone {
    move |text: &str| {
        let Ok(number) = text.parse::<u16>() else {
            return Err(help::invalid(
                help::ROOT,
                None,
                "number",
                &[("value", text.to_owned())],
            ));
        };
        new(number).map_err(|_| {
            let slots = [("value", number.to_string()), ("high", high.to_string())];
            help::invalid(CREATE_PATH, Some(option), "range", &slots)
        })
    }
}

// The arguments of `create`: where the interface goes, its label, and its create attributes,
// each named as the report names it and left to the firmware when omitted.
#[derive(clap::Args, Debug)]
pub(crate) struct CreateArguments {
    #[arg(long)]
    label: ConstructName,
    #[arg(long, value_name = "CONTAINER", value_parser = identity::of(Family::Dprc))]
    container: Option<Identity>,
    #[arg(
        long,
        value_name = "LIST",
        action = clap::ArgAction::Set,
        hide_possible_values = true,
        value_delimiter = ',',
        value_parser = PossibleValuesParser::new(OPTION_WORDS.iter().map(String::as_str))
    )]
    options: Vec<String>,
    #[arg(long, value_parser = ranged("num-queues", NumQueues::new, NumQueues::HI))]
    num_queues: Option<NumQueues>,
    #[arg(long, value_parser = ranged("num-tcs", NumTcs::new, NumTcs::HI))]
    num_tcs: Option<NumTcs>,
    #[arg(long, value_parser = ranged("mac-filter-entries", MacFilterEntries::new, MacFilterEntries::HI))]
    mac_filter_entries: Option<MacFilterEntries>,
    #[arg(long, value_parser = ranged("vlan-filter-entries", VlanFilterEntries::new, VlanFilterEntries::HI))]
    vlan_filter_entries: Option<VlanFilterEntries>,
    #[arg(long, value_parser = ranged("qos-entries", QosEntries::new, QosEntries::HI))]
    qos_entries: Option<QosEntries>,
    #[arg(long, value_parser = ranged("fs-entries", FsEntries::new, FsEntries::HI))]
    fs_entries: Option<FsEntries>,
    #[arg(long, value_parser = ranged("num-cgs", NumCgs::new, NumCgs::HI))]
    num_cgs: Option<NumCgs>,
    #[arg(long, value_parser = ranged("dist-key-size", DistKeySize::new, DistKeySize::HI))]
    dist_key_size: Option<DistKeySize>,
    #[arg(long, value_parser = ranged("num-ceetm-ch", NumCeetmCh::new, NumCeetmCh::HI))]
    num_ceetm_ch: Option<NumCeetmCh>,
    #[arg(long, value_parser = ranged("num-opr", NumOpr::new, NumOpr::HI))]
    num_opr: Option<NumOpr>,
}

impl Create for Objects {
    type Arguments = CreateArguments;
    type Library = NetworkInterfaces;

    // The library sets the placement in the create block (object-mutations design D1).
    fn operands(arguments: &CreateArguments) -> Result<CreateOperands, Failure> {
        let default = DpniCfg::defaults();
        Ok(CreateOperands {
            container: arguments
                .container
                .map(|container| DprcId::new(container.object.ordinal())),
            label: arguments.label.clone(),
            configuration: DpniCfg {
                options: option_mask(&arguments.options),
                num_queues: arguments.num_queues.unwrap_or(default.num_queues),
                num_tcs: arguments.num_tcs.unwrap_or(default.num_tcs),
                mac_filter_entries: arguments
                    .mac_filter_entries
                    .unwrap_or(default.mac_filter_entries),
                vlan_filter_entries: arguments
                    .vlan_filter_entries
                    .unwrap_or(default.vlan_filter_entries),
                qos_entries: arguments.qos_entries.unwrap_or(default.qos_entries),
                fs_entries: arguments.fs_entries.unwrap_or(default.fs_entries),
                num_cgs: arguments.num_cgs.unwrap_or(default.num_cgs),
                dist_key_size: arguments.dist_key_size.unwrap_or(default.dist_key_size),
                num_ceetm_ch: arguments.num_ceetm_ch.unwrap_or(default.num_ceetm_ch),
                num_opr: arguments.num_opr.unwrap_or(default.num_opr),
                ..default
            },
        })
    }
}

impl Destroy for Objects {
    type Arguments = ObjectArguments;
    type Library = NetworkInterfaces;

    fn operands(arguments: &ObjectArguments) -> Result<DestroyOperands, Failure> {
        Ok(DestroyOperands {
            interface: DpniId::new(arguments.object.object.ordinal()),
        })
    }
}

/// The catalogue path of `connect`, which holds why a peer is refused.
const CONNECT_PATH: &str = "object dpni connect";

/// Reads `text` as what a network interface connects to, a `dpmac.N` or a `dpni.N`; clap
/// reports its refusal as a usage error.
fn peer(text: &str) -> Result<Identity, String> {
    let identity = Identity::parse(text)?;
    let own = identity.object.family();
    if identity.interface.is_some() {
        if matches!(own, Family::Dpsw | Family::Dpdmux) {
            let slots = [("value", text.to_owned()), ("family", own.to_string())];
            return Err(help::invalid(CONNECT_PATH, None, "interface", &slots));
        }
        let slots = [("family", own.to_string())];
        return Err(help::invalid("object", None, "no_interfaces", &slots));
    }
    if !matches!(own, Family::Dpmac | Family::Dpni) {
        let slots = [
            ("object", identity.object.to_string()),
            ("own", own.to_string()),
        ];
        return Err(help::invalid(CONNECT_PATH, None, "family", &slots));
    }
    Ok(identity)
}

// The arguments of `connect`: the interface, the port or interface it connects to, and whether
// the interfaces are plugged first.
#[derive(clap::Args, Debug)]
pub(crate) struct ConnectArguments {
    #[arg(value_name = "OBJECT", value_parser = identity::of(FAMILY))]
    object: Identity,
    #[arg(value_name = "PEER", value_parser = peer)]
    peer: Identity,
    #[arg(long)]
    plug: Option<bool>,
}

impl Connect for Objects {
    type Arguments = ConnectArguments;
    type Library = NetworkInterfaces;

    fn operands(arguments: &ConnectArguments) -> Result<ConnectOperands, Failure> {
        let ordinal = arguments.peer.object.ordinal();
        Ok(ConnectOperands {
            interface: DpniId::new(arguments.object.object.ordinal()),
            // The peer parser takes only a dpmac or a dpni.
            peer: match arguments.peer.object.family() {
                Family::Dpmac => Peer::Port(DpmacId::new(ordinal)),
                _ => Peer::Interface(DpniId::new(ordinal)),
            },
            plug: arguments.plug.unwrap_or(true),
        })
    }
}

impl Disconnect for Objects {
    type Arguments = ObjectArguments;
    type Library = NetworkInterfaces;

    fn operands(arguments: &ObjectArguments) -> Result<DisconnectOperands, Failure> {
        Ok(DisconnectOperands {
            interface: DpniId::new(arguments.object.object.ordinal()),
        })
    }
}

/// The catalogue path of `config`, which holds why a MAC is refused.
const CONFIG_PATH: &str = "object dpni config";

/// Reads `text` as a MAC address; clap reports its refusal as a usage error.
fn mac(text: &str) -> Result<MacAddr, String> {
    text.parse().map_err(|_| {
        let slots = [("value", text.to_owned())];
        help::invalid(CONFIG_PATH, Some("mac"), "mac", &slots)
    })
}

// The arguments of `config`: the interface, and at least one attribute to set.
#[derive(clap::Args, Debug)]
pub(crate) struct ConfigArguments {
    #[arg(value_name = "OBJECT", value_parser = identity::of(FAMILY))]
    object: Identity,
    #[arg(long, required_unless_present = "mac")]
    label: Option<ConstructName>,
    #[arg(long, required_unless_present = "label", value_parser = mac)]
    mac: Option<MacAddr>,
}

impl Config for Objects {
    type Arguments = ConfigArguments;
    type Library = NetworkInterfaces;

    fn operands(arguments: &ConfigArguments) -> Result<ConfigOperands, Failure> {
        Ok(ConfigOperands {
            interface: DpniId::new(arguments.object.object.ordinal()),
            label: arguments.label.clone(),
            mac: arguments.mac,
        })
    }
}

impl Bind for Objects {
    type Arguments = ObjectArguments;
    type Library = NetworkInterfaces;

    fn operands(arguments: &ObjectArguments) -> Result<BindOperands, Failure> {
        Ok(BindOperands {
            interface: DpniId::new(arguments.object.object.ordinal()),
        })
    }
}

impl Unbind for Objects {
    type Arguments = ObjectArguments;
    type Library = NetworkInterfaces;

    fn operands(arguments: &ObjectArguments) -> Result<UnbindOperands, Failure> {
        Ok(UnbindOperands {
            interface: DpniId::new(arguments.object.object.ordinal()),
        })
    }
}

impl NetworkInterface {
    /// The network interface `id`, read from `mc` and its host `kernel` under the root container
    /// `root`.
    ///
    /// # Errors
    /// Propagates a backend read error, and refuses an object no container holds.
    pub(crate) fn read<M: McControl, K: KernelControl>(
        mc: &M,
        kernel: &K,
        id: Identity,
        root: &str,
    ) -> Result<Self, Failure> {
        let dpni = DpniId::new(id.object.ordinal());
        let (holder, row) = verbs::held(mc, id, root)?;
        // The board reports a dpni's MAC and attributes only for the root's own dpnis.
        let observed = match holder {
            None => mc.observe()?.dpnis.into_iter().find(|seen| seen.id == dpni),
            Some(_) => None,
        };
        let (mac, attributes) = observed.map_or((None, None), |seen| {
            (
                seen.mac.map(MacAddress),
                seen.cfg_observation.as_ref().map(Attributes::of),
            )
        });
        let peer = mc.dprc_get_connection(dpni)?;
        let label = row.label.as_str();
        Ok(Self {
            id,
            container: verbs::container_text(holder, root),
            label: Maybe((!label.is_empty()).then(|| Label(label.into()))),
            plugged: row.plugged,
            mac,
            connection: if peer.is_some() {
                Connection::Connected
            } else {
                Connection::Disconnected
            },
            peer: Maybe(peer.map(|object| object.to_string())),
            link: Link(mc.dpni_get_link_state(dpni)?),
            driver: Maybe(kernel.dpni_driver(dpni)?.map(Driver)),
            interface: Maybe(kernel.netdev_of(dpni)?.map(InterfaceName)),
            attributes,
        })
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::path::Path;

    use dpaa2_api::contract::fake::FakeBackend;
    use dpaa2_api::core::model::{DpniId, DprcId, MacAddr, ObjectRef, ObservedDpni};
    use dpaa2_api::families::dpni::RAW_ESCAPE_VARIANTS;
    use dpaa2_api::families::pool_lifecycle::{ObservedPoolObject, RawLabel};

    use super::super::super::identity::Identity;
    use super::super::super::verbs::ReadBack;
    use super::{ESCAPES, FAMILY, OPTION_WORDS, Objects, option_mask};
    use crate::report::Value;
    use crate::report::cell::ObjectOptions;

    // `--options` accepts every raw bit the library carries.
    #[test]
    fn every_raw_bit_of_the_library_is_accepted() {
        assert_eq!(ESCAPES.len(), RAW_ESCAPE_VARIANTS.len());
    }

    // Each word `--options` accepts names one option, which the report prints as that word.
    #[test]
    fn every_accepted_option_word_prints_back_as_itself() {
        for word in OPTION_WORDS.iter() {
            let mask = option_mask(std::slice::from_ref(word));
            assert_eq!(ObjectOptions::dpni(&mask).cell(), *word);
        }
    }

    // The read of an unchanged board, taken twice, is the same report.
    #[test]
    fn a_dpni_read_twice_is_unchanged() {
        let board = FakeBackend::new()
            .with_dpni(ObservedDpni {
                id: DpniId::new(3),
                label: None,
                connected_to: None,
                mac: Some(MacAddr::new([2, 0, 0, 0, 0, 3])),
                netdev: None,
                attributes: BTreeMap::new(),
                cfg_observation: None,
            })
            .with_pool_object(
                DprcId::ROOT,
                ObservedPoolObject {
                    object: ObjectRef::new(FAMILY, 3),
                    label: RawLabel::from("wan0"),
                    plugged: true,
                    drawn: false,
                },
            );
        let kernel = FakeBackend::new();
        let read = || {
            let object = Identity::of(ObjectRef::new(FAMILY, 3));
            Objects::read_back(
                &board,
                &kernel,
                object,
                "dprc.1",
                Path::new("/no/such/file"),
            )
            .unwrap()
            .unwrap()
        };
        assert_eq!(read(), read());
    }
}
