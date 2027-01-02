//! `dpaa2ctl object dpmac`: the MAC ports of the board (nested-cli task 5.1; nested-cli task 5.3),
//! and the verb that labels them (object-mutations task 3.5).

use std::collections::BTreeMap;
use std::path::Path;

use dpaa2_api::contract::{KernelControl, McControl, WireRead};
use dpaa2_api::core::error::Error;
use dpaa2_api::core::family::Family;
use dpaa2_api::core::model::{DpmacId, MacAddr, ObjectRef};
use dpaa2_api::families::dpmac::{CounterRead, CounterReadout, RootPeer};
use dpaa2_tools::orchestration::mutation::families::dpmac::MacPorts;
use dpaa2_tools::orchestration::passes;
use dpaa2_tools::orchestration::run::Run;
use dpaa2_tools::status::{self, PortMacFace};

use super::super::identity::Identity;
use super::super::verbs::{
    List, ListArguments, ObjectList, ReadBack, Show, label_config, object_arguments,
};
use crate::configuration;
use crate::error::mapping::OBJECT_NOT_FOUND;
use crate::error::refusal::ObjectNotFound;
use crate::error::report::{ErrorReport, Failure, Reason};
use crate::report::cell::{
    Carrier, DpmacLinkType, EthernetInterface, Label, MacAddress, Maybe, PortArbitration,
    PortMacRelation,
};
use crate::report::{Value, Volatile};

/// The family this module reads.
pub(crate) const FAMILY: Family = Family::Dpmac;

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

label_config!(MacPorts);

crate::report::report! {
    /// How many counter rows the board printed, and how many its firmware has.
    #[derive(PartialEq)]
    record CounterRows {
        read: usize,
        expected: usize,
    }
    /// One counter, under the board's own name for it.
    record Counter {
        counter: String,
        value: Option<u64>,
    }
    /// One counter of rows that do not match the firmware's, under the board's own name for
    /// it, marked by whether the firmware lists it; `unknown` for a listed row that did not
    /// come.
    record MarkedCounter {
        counter: String,
        value: Option<u64>,
        expected: bool,
    }
    /// One MAC port: its attributes, who owns it, its peer, the MAC relation, the carrier and
    /// the counters, each marked by whether the firmware lists it where the board's counter
    /// rows do not match its firmware's; `-` where nothing applies.
    #[derive(PartialEq)]
    show Port("dpmac", 1) {
        #[serde(flatten)]
        id: Identity,
        label: Maybe<Label>,
        link_type: DpmacLinkType,
        eth_if: EthernetInterface,
        max_rate: u32,
        mac: MacAddress,
        arbitration: PortArbitration,
        peer: Maybe<String>,
        mac_relation: Maybe<PortMacRelation>,
        carrier: Carrier,
        counter_rows: CounterRows,
        counters: Volatile<Counters>,
    }
}

/// The counters of a port: as its firmware lists them, or, where the rows do not match, every
/// row read then every listed row that did not come, each marked by whether the firmware
/// lists it.
#[derive(serde::Serialize, Debug)]
#[serde(untagged)]
pub enum Counters {
    /// The rows match the firmware's.
    Listed(Vec<Counter>),
    /// The rows do not match the firmware's.
    Marked(Vec<MarkedCounter>),
}

impl Value for Counters {
    fn cell(&self) -> String {
        match self {
            Self::Listed(rows) => rows.cell(),
            Self::Marked(rows) => rows.cell(),
        }
    }

    fn show(&self, key: &str, depth: usize, color: bool, out: &mut String) {
        match self {
            Self::Listed(rows) => rows.show(key, depth, color, out),
            Self::Marked(rows) => rows.show(key, depth, color, out),
        }
    }
}

/// A counter's value; `None` for one the firmware did not answer.
const fn value_of(read: CounterRead) -> Option<u64> {
    match read {
        CounterRead::Known(value) => Some(value),
        CounterRead::NotInVocabulary | CounterRead::NotRead => None,
    }
}

/// The MAC the configuration file declares for `dpmac`; none when the file does not exist or
/// declares none.
fn declared_mac(config: &Path, dpmac: DpmacId) -> Result<Option<MacAddr>, Failure> {
    Ok(configuration::load_if_present(config)?.and_then(|intent| {
        intent
            .ports
            .iter()
            .find(|port| port.dpmac == dpmac)
            .and_then(|port| port.mac)
    }))
}

/// The dpmacs that sit on a demux uplink, read from every demux on the board.
fn uplinks<M: McControl, K>(run: &Run<M, K>) -> Result<BTreeMap<DpmacId, ObjectRef>, Error> {
    let mc = run.mc();
    let mut rows = status::dpdmux_details(mc, run.root())?;
    for child in mc.observe_containers()?.keys() {
        rows.extend(status::dpdmux_details(mc, *child)?);
    }
    Ok(status::mux_uplinks(&rows))
}

impl Show for Objects {
    type Arguments = ObjectArguments;
    type Report = Port;

    fn show<M: McControl, K: KernelControl>(
        run: &Run<M, K>,
        arguments: &ObjectArguments,
        root: &str,
        config: &Path,
    ) -> Result<Port, Failure> {
        Port::read(run, arguments.object, root, config)
    }
}

impl ReadBack for Objects {
    const FAMILY: Family = FAMILY;
    type Report = Port;

    fn read_back<M: McControl + WireRead, K: KernelControl>(
        run: &Run<M, K>,
        object: Identity,
        root: &str,
        config: &Path,
    ) -> Result<Option<Port>, Failure> {
        Port::read(run, object, root, config).map(Some)
    }
}

impl Port {
    /// The MAC port `id`, read on the run `run` under the root container `root`;
    /// `config` is the configuration file whose declared MAC judges the port's MAC relation.
    ///
    /// # Errors
    /// Propagates a backend read error, and refuses a port the root container does not hold.
    pub(crate) fn read<M: McControl, K: KernelControl>(
        run: &Run<M, K>,
        id: Identity,
        root: &str,
        config: &Path,
    ) -> Result<Self, Failure> {
        let (mc, kernel) = (run.mc(), run.kernel());
        let dpmac = DpmacId::new(id.object.ordinal());
        let Some(row) = mc
            .observe_objects(None)?
            .into_iter()
            .find(|row| row.object == id.object)
        else {
            let absent = ObjectNotFound {
                object: id.object,
                container: root.to_owned(),
            };
            let reason = Reason::of(OBJECT_NOT_FOUND, &absent);
            return Err(Failure::refused(ErrorReport::from(reason)));
        };
        let declared = declared_mac(config, dpmac)?;
        let topology = passes::observe(mc, kernel)?;
        let uplinks = uplinks(run)?;
        let reading = status::port_reading(mc, kernel, dpmac, declared, &topology, &uplinks)?;
        let peer = reading.peer.map(|peer| match peer {
            RootPeer::Dpni(dpni) => dpni.id.to_string(),
            RootPeer::MuxUplink(mux) => mux.to_string(),
        });
        let mac_relation = match reading.mac_face {
            PortMacFace::MuxFed(_) => None,
            PortMacFace::Judged(relation) => Some(PortMacRelation(relation)),
        };
        let observation = reading.observation;
        let (counter_rows, counters) = match observation.counters {
            CounterReadout::Vocabulary(rows) => (
                CounterRows {
                    read: rows.len(),
                    expected: rows.len(),
                },
                Counters::Listed(
                    rows.into_iter()
                        .map(|(counter, read)| Counter {
                            counter,
                            value: value_of(read),
                        })
                        .collect(),
                ),
            ),
            CounterReadout::VersionSignal {
                expected,
                got,
                rows,
            } => (
                CounterRows {
                    read: got,
                    expected,
                },
                Counters::Marked(
                    rows.into_iter()
                        .map(|row| MarkedCounter {
                            counter: row.counter,
                            value: value_of(row.value),
                            expected: row.expected,
                        })
                        .collect(),
                ),
            ),
        };
        let label = row.label.as_str();
        Ok(Self {
            id,
            label: Maybe((!label.is_empty()).then(|| Label(label.into()))),
            link_type: DpmacLinkType(observation.link_type),
            eth_if: EthernetInterface(observation.eth_if),
            max_rate: observation.max_rate,
            mac: MacAddress(observation.mac),
            arbitration: PortArbitration(reading.arbitration),
            peer: Maybe(peer),
            mac_relation: Maybe(mac_relation),
            carrier: Carrier(reading.carrier?),
            counter_rows,
            counters: Volatile(counters),
        })
    }
}

#[cfg(test)]
mod tests {
    use dpaa2_api::core::model::{MacAddr, ObjectRef};
    use dpaa2_api::families::dpmac::{Arbitration, CarrierReading, EthIf, LinkType};

    use super::super::super::identity::Identity;
    use super::{Counter, CounterRows, Counters, FAMILY, Port};
    use crate::report::Volatile;
    use crate::report::cell::{
        Carrier, DpmacLinkType, EthernetInterface, MacAddress, Maybe, PortArbitration,
    };

    /// dpmac.7 with `frames` on its one counter, connected to `peer` when one is given.
    fn port(frames: u64, peer: Option<&str>) -> Port {
        Port {
            id: Identity::of(ObjectRef::new(FAMILY, 7)),
            label: Maybe(None),
            link_type: DpmacLinkType(LinkType::PhyManaged),
            eth_if: EthernetInterface(EthIf::Usxgmii),
            max_rate: 10_000,
            mac: MacAddress(MacAddr::new([2, 0, 0, 0, 0, 7])),
            arbitration: PortArbitration(Arbitration::Offered),
            peer: Maybe(peer.map(str::to_owned)),
            mac_relation: Maybe(None),
            carrier: Carrier(CarrierReading::Up),
            counter_rows: CounterRows {
                read: 1,
                expected: 1,
            },
            counters: Volatile(Counters::Listed(vec![Counter {
                counter: "frames".to_owned(),
                value: Some(frames),
            }])),
        }
    }

    #[test]
    fn a_port_whose_counters_alone_moved_is_unchanged() {
        assert_eq!(port(1, Some("dpni.1")), port(2, Some("dpni.1")));
        assert_ne!(port(1, Some("dpni.1")), port(1, None));
    }
}
