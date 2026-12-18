//! `dpaa2ctl object dpmac`: the MAC ports of the board (nested-cli task 5.1; nested-cli task 5.3).

use std::collections::BTreeMap;
use std::path::Path;

use dpaa2_api::contract::{KernelControl, McControl};
use dpaa2_api::core::error::Error;
use dpaa2_api::core::family::Family;
use dpaa2_api::core::model::{DpmacId, DprcId, MacAddr, ObjectRef};
use dpaa2_api::families::dpmac::{CounterRead, CounterReadout, RootPeer};
use dpaa2_tools::engine;
use dpaa2_tools::status::{self, PortMacFace};

use super::super::identity::{self, Identity};
use super::super::verbs::{List, ListArguments, ObjectList, Show};
use crate::configuration;
use crate::error::mapping::OBJECT_NOT_FOUND;
use crate::error::refusal::ObjectNotFound;
use crate::error::report::{ErrorReport, Failure, Reason};
use crate::report::cell::{
    Carrier, DpmacLinkType, EthernetInterface, Label, MacAddress, Maybe, PortArbitration,
    PortMacRelation,
};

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

#[derive(clap::Args, Debug)]
pub(crate) struct ShowArguments {
    /// The port to show.
    #[arg(
        value_name = "OBJECT",
        value_parser = identity::of(FAMILY),
        help = "The port to show, written dpmac.N"
    )]
    object: Identity,
}

crate::report::report! {
    /// How many counter rows the board printed, and how many its firmware has.
    record CounterRows {
        read: usize,
        expected: usize,
    }
    /// One counter, under the board's own name for it.
    record Counter {
        counter: String,
        value: Option<u64>,
    }
    /// One MAC port: its attributes, who owns it, its peer, the MAC relation, the carrier and
    /// the counters; `unknown` where the board's counter rows do not match its firmware's, `-`
    /// where nothing applies.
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
        counters: Option<Vec<Counter>>,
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

/// The dpmacs that sit on a demux uplink, read as `status --detail` reads them.
fn uplinks<M: McControl>(mc: &M) -> Result<BTreeMap<DpmacId, ObjectRef>, Error> {
    let mut rows = status::dpdmux_details(mc, DprcId::ROOT)?;
    for child in mc.observe_containers()?.keys() {
        rows.extend(status::dpdmux_details(mc, *child)?);
    }
    Ok(status::mux_uplinks(&rows))
}

impl Show for Objects {
    type Arguments = ShowArguments;
    type Report = Port;

    fn show<M: McControl, K: KernelControl>(
        mc: &M,
        kernel: &K,
        arguments: &ShowArguments,
        root: &str,
        config: &Path,
    ) -> Result<Port, Failure> {
        let id = arguments.object;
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
        let topology = engine::observe(mc, kernel)?;
        let uplinks = uplinks(mc)?;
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
                Some(
                    rows.into_iter()
                        .map(|(counter, read)| Counter {
                            counter,
                            value: match read {
                                CounterRead::Known(value) => Some(value),
                                CounterRead::NotInVocabulary => None,
                            },
                        })
                        .collect(),
                ),
            ),
            CounterReadout::VersionSignal { expected, got } => (
                CounterRows {
                    read: got,
                    expected,
                },
                None,
            ),
        };
        let label = row.label.as_str();
        Ok(Port {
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
            counters,
        })
    }
}
