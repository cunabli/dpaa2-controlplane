//! `dpaa2ctl object dpni`: the network interfaces of the board (nested-cli task 5.1;
//! nested-cli task 5.2).

use std::path::Path;

use dpaa2_api::contract::{KernelControl, McControl, WireRead};
use dpaa2_api::core::family::Family;
use dpaa2_api::core::model::DpniId;
use dpaa2_api::families::dpni::DpniObservation;

use super::super::identity::{self, Identity};
use super::super::verbs::{self, List, ListArguments, ObjectList, ReadBack, Show};
use crate::error::report::Failure;
use crate::report::cell::{
    Connection, Driver, InterfaceName, Label, Link, MacAddress, Maybe, ObjectOptions,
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
        num_ceetm_ch: u16,
        num_opr: u16,
    }
    /// One network interface: where it is held, its peer and link, the kernel's view of it and
    /// its attributes; `unknown` where the board reports no MAC or attributes, `-` where nothing
    /// applies.
    #[derive(PartialEq)]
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
    use dpaa2_api::families::pool_lifecycle::{ObservedPoolObject, RawLabel};

    use super::super::super::identity::Identity;
    use super::super::super::verbs::ReadBack;
    use super::{FAMILY, Objects};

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
