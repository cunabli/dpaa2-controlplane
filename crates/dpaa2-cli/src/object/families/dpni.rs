//! `dpaa2ctl object dpni`: the network interfaces of the board (nested-cli task 5.1;
//! nested-cli task 5.2).

use std::path::Path;

use dpaa2_api::contract::{KernelControl, McControl};
use dpaa2_api::core::family::Family;
use dpaa2_api::core::model::DpniId;
use dpaa2_api::families::dpni::DpniObservation;

use super::super::identity::{self, Identity};
use super::super::verbs::{List, ListArguments, ObjectList, Show};
use crate::error::mapping::OBJECT_NOT_FOUND;
use crate::error::refusal::ObjectNotFound;
use crate::error::report::{ErrorReport, Failure, Reason};
use crate::report::cell::{
    Connection, DpniOptions, Driver, InterfaceName, Label, Link, MacAddress, Maybe,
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
pub(crate) struct ShowArguments {
    /// The network interface to show.
    #[arg(
        value_name = "OBJECT",
        value_parser = identity::of(FAMILY),
        help = "The network interface to show, written dpni.N"
    )]
    object: Identity,
}

crate::report::report! {
    /// The attributes the board reports of a network interface.
    record Attributes {
        options: DpniOptions,
        num_queues: u16,
        num_tcs: u16,
        mac_filter_entries: u16,
        vlan_filter_entries: u16,
        qos_entries: u16,
        fs_entries: u16,
        num_cgs: u16,
        num_ceetm_ch: u16,
        num_opr: u16,
    }
    /// One network interface: where it is held, its peer and link, the kernel's view of it and
    /// its attributes; `unknown` where the board reports no MAC or attributes, `-` where nothing
    /// applies.
    show NetworkInterface("dpni", 1) {
        #[serde(flatten)]
        id: Identity,
        container: String,
        label: Maybe<Label>,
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
    fn of(observed: DpniObservation) -> Self {
        Self {
            options: DpniOptions(observed.options),
            num_queues: observed.num_queues.get(),
            num_tcs: observed.num_tcs.get(),
            mac_filter_entries: observed.mac_filter_entries.get(),
            vlan_filter_entries: observed.vlan_filter_entries.get(),
            qos_entries: observed.qos_entries.get(),
            fs_entries: observed.fs_entries.get(),
            num_cgs: observed.num_cgs.get(),
            num_ceetm_ch: observed.num_ceetm_ch.get(),
            num_opr: observed.num_opr.get(),
        }
    }
}

impl Show for Objects {
    type Arguments = ShowArguments;
    type Report = NetworkInterface;

    fn show<M: McControl, K: KernelControl>(
        mc: &M,
        kernel: &K,
        arguments: &ShowArguments,
        root: &str,
        _config: &Path,
    ) -> Result<NetworkInterface, Failure> {
        let id = arguments.object;
        let dpni = DpniId::new(id.object.ordinal());
        let mut held = None;
        if let Some(row) = mc
            .observe_objects(None)?
            .into_iter()
            .find(|row| row.object == id.object)
        {
            held = Some((root.to_owned(), row, true));
        } else {
            for child in mc.observe_containers()?.into_keys() {
                let rows = mc.observe_objects(Some(child))?;
                if let Some(row) = rows.into_iter().find(|row| row.object == id.object) {
                    held = Some((child.to_string(), row, false));
                    break;
                }
            }
        }
        let Some((container, row, in_root)) = held else {
            let absent = ObjectNotFound {
                object: id.object,
                container: root.to_owned(),
            };
            let reason = Reason::of(OBJECT_NOT_FOUND, &absent);
            return Err(Failure::refused(ErrorReport::from(reason)));
        };
        // The board reports a dpni's MAC and attributes only for the root's own dpnis.
        let observed = if in_root {
            mc.observe()?.dpnis.into_iter().find(|seen| seen.id == dpni)
        } else {
            None
        };
        let (mac, attributes) = observed.map_or((None, None), |seen| {
            (
                seen.mac.map(MacAddress),
                seen.cfg_observation.map(Attributes::of),
            )
        });
        let peer = mc.dprc_get_connection(dpni)?;
        let label = row.label.as_str();
        Ok(NetworkInterface {
            id,
            container,
            label: Maybe((!label.is_empty()).then(|| Label(label.into()))),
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
