//! Status reporting: per-port lifecycle and the desired-vs-actual delta.
//!
//! `status` is a first-class surface (proposal): it prints each managed object's
//! lifecycle state and whether the system has diverged from desired, and the caller
//! exits non-zero on divergence.

use core::fmt;
use std::collections::BTreeMap;

use dpaa2_api::contract::{
    DpdmuxDetail, DpseciDetail, DpswDetail, DpswIfFace, KernelControl, McControl,
};
use dpaa2_api::core::error::Error;
use dpaa2_api::core::family::Family;
use dpaa2_api::core::model::{
    DesiredTopology, DpmacId, DprcId, Lifecycle, MacAddr, ObjectRef, ObservedTopology,
};
use dpaa2_api::core::types::ConstructName;
use dpaa2_api::families::dpmac::{
    Arbitration, CarrierReading, CounterReadout, DpmacObservation, MacRelation, RootPeer,
    carrier_source, judge_arbitration, judge_mac_relation_observed, peer_observation_from_root,
};
use dpaa2_api::plan::Plan;
use dpaa2_api::plan::dpdmux::UPLINK_IF;
use dpaa2_api::plan::reconcile::reconcile;

/// The status of one managed port.
#[derive(Clone, Debug)]
pub struct PortStatus {
    /// The port's stable DPMAC anchor.
    pub dpmac: DpmacId,
    /// The configured stable name (the dpaa2-api newtype; rendered to a string only at
    /// the print site).
    pub name: ConstructName,
    /// The lifecycle of the matched DPNI, or `Absent` if none is connected.
    pub lifecycle: Lifecycle,
    /// The current (pre-rename) netdev, if any.
    pub netdev: Option<String>,
}

/// A full status report for the managed subgraph.
#[derive(Clone, Debug)]
pub struct StatusReport {
    /// One entry per configured port.
    pub ports: Vec<PortStatus>,
    /// The delta that reconcile would still act on (empty when converged).
    pub plan: Plan,
}

impl StatusReport {
    /// Computes status by matching desired ports against observed state.
    #[must_use]
    pub fn compute(desired: &DesiredTopology, observed: &ObservedTopology) -> Self {
        let ports = desired
            .ports()
            .iter()
            .map(|p| {
                let matched = observed.dpni_connected_to(p.dpmac);
                PortStatus {
                    dpmac: p.dpmac,
                    name: p.name.clone(),
                    lifecycle: matched.map_or(
                        Lifecycle::Absent,
                        dpaa2_api::core::model::ObservedDpni::lifecycle,
                    ),
                    netdev: matched.and_then(|d| d.netdev.clone()),
                }
            })
            .collect();
        let plan = reconcile(desired, observed);
        Self { ports, plan }
    }

    /// Returns `true` when the system has diverged from desired: either work
    /// remains, or drift / an assert mismatch was reported.
    #[must_use]
    pub fn has_diverged(&self) -> bool {
        !self.plan.is_converged() || self.plan.has_divergence()
    }
}

/// One port's read-only detail surface (provisioning-cli spec "The CLI exposes a read-only
/// port-detail view"): the four observed facets an operator inspects. Display-only by
/// construct — [`port_details`] computes it after `reconcile`, and no field here is ever an
/// input to a plan, drift, or assertion (link readings lag PHY reality per V-LINK-2;
/// counters are traffic-dependent).
#[derive(Clone, Debug)]
pub struct PortDetail {
    /// The port's stable DPMAC anchor.
    pub dpmac: DpmacId,
    /// The configured stable name (rendered to a string only at the print site).
    pub name: ConstructName,
    /// Who owns the port, judged from the observed peer ([`judge_arbitration`]).
    pub arbitration: Arbitration,
    /// The port's MAC face: a judged dpni relation, or the feeding demux when mux-fed.
    pub mac_face: PortMacFace,
    /// The link carrier, judged display-only from the read-back ([`CarrierReading`]).
    pub carrier: CarrierReading,
    /// The vocabulary-checked counter read-back (DPMAC-I7; dpmac-typestate design D4).
    pub counters: CounterReadout,
}

/// One port's MAC face in the detail view (dpdmux-typestate task 6.1). The MAC relation is
/// scoped to the direct dpni↔dpmac edge by construction (dpdmux-typestate design D4), so a
/// mux-fed port carries the demux instead of a judgment — never `Mismatched`, never blank
/// (provisioning-cli delta scenario "A mux-fed dpmac port renders honestly").
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PortMacFace {
    /// The port's dpni edge was judged ([`judge_mac_relation_observed`]).
    Judged(MacRelation),
    /// The demux whose uplink feeds the port; the MAC judgment is out of scope.
    MuxFed(ObjectRef),
}

/// Computes the read-only per-port detail surface from board read-backs (provisioning-cli
/// spec). For each declared port it reads the dpmac observation
/// ([`McControl::observe_dpmac`]), judges arbitration from the observed peer dpni
/// ([`judge_arbitration`]), judges the MAC relation ([`judge_mac_relation_observed`]) from the
/// peer's primary MAC against the port's burned-in MAC and any intent-declared value, and reads the
/// carrier of the device the arbitration mapping picks ([`carrier_source`] +
/// [`KernelControl::carrier`]), judging it into a [`CarrierReading`]. Every facet is sourced
/// from a read-back; none re-derives a judgment.
///
/// Display-only by construct: this runs after `reconcile` and feeds only the detail render —
/// it is never an input to the plan the exit code gates on.
///
/// Cross-container peers are not derivable from the root topology, so a dpmac with no root
/// peer reads as `Offered` here; a same-container kernel peer reads `KernelOwned`. That is
/// the kernel-regime port the spec scenario covers; `RemoteOwned` needs a cross-container
/// observation this root-scoped read does not carry.
///
/// A dpmac in `mux_uplinks` ([`mux_uplinks`]) reads [`RootPeer::MuxUplink`] ahead of any dpni
/// lookup; its face is [`PortMacFace::MuxFed`], never judged (dpdmux-typestate task 6.1).
///
/// # Errors
/// Propagates a backend read failure ([`McControl::observe_dpmac`] or
/// [`KernelControl::carrier`]).
pub fn port_details<M: McControl, K: KernelControl>(
    mc: &M,
    kernel: &K,
    desired: &DesiredTopology,
    observed: &ObservedTopology,
    mux_uplinks: &BTreeMap<DpmacId, ObjectRef>,
) -> Result<Vec<PortDetail>, Error> {
    desired
        .ports()
        .iter()
        .map(|p| {
            let reading = port_reading(mc, kernel, p.dpmac, p.mac, observed, mux_uplinks)?;
            Ok(PortDetail {
                dpmac: p.dpmac,
                name: p.name.clone(),
                arbitration: reading.arbitration,
                mac_face: reading.mac_face,
                carrier: reading.carrier?,
                counters: reading.observation.counters,
            })
        })
        .collect()
}

/// One dpmac's read-only detail, before it is tied to a declared port (nested-cli task 5.3):
/// the dpmac observation and the facets [`port_details`] judges from it. Display-only by
/// construct, like [`PortDetail`].
#[derive(Debug)]
pub struct PortReading<'a> {
    /// The dpmac observation: attributes, burned-in MAC and counters.
    pub observation: DpmacObservation,
    /// What the root-scoped read finds on the far side of the dpmac.
    pub peer: Option<RootPeer<'a>>,
    /// Who owns the port, judged from the observed peer ([`judge_arbitration`]).
    pub arbitration: Arbitration,
    /// The port's MAC face: a judged dpni relation, or the feeding demux when mux-fed.
    pub mac_face: PortMacFace,
    /// The link carrier, or the error of its read.
    pub carrier: Result<CarrierReading, Error>,
}

/// Reads one dpmac and judges its detail facets as [`port_details`] does for a declared port,
/// against the intent-declared MAC `declared` (`None` when intent declares none)
/// (nested-cli task 5.3).
///
/// # Errors
/// Propagates a [`McControl::observe_dpmac`] failure; a [`KernelControl::carrier`] failure is
/// carried in [`PortReading::carrier`].
pub fn port_reading<'a, M: McControl, K: KernelControl>(
    mc: &M,
    kernel: &K,
    dpmac: DpmacId,
    declared: Option<MacAddr>,
    observed: &'a ObservedTopology,
    mux_uplinks: &BTreeMap<DpmacId, ObjectRef>,
) -> Result<PortReading<'a>, Error> {
    let obs = mc.observe_dpmac(dpmac)?;
    let peer = mux_uplinks.get(&dpmac).map_or_else(
        || observed.dpni_connected_to(dpmac).map(RootPeer::Dpni),
        |&mux| Some(RootPeer::MuxUplink(mux)),
    );
    let arbitration = judge_arbitration(peer_observation_from_root(peer));
    // Mux-fed: out of scope for the dpni edge, so the judgment is not invoked.
    let mac_face = match peer {
        Some(RootPeer::MuxUplink(mux)) => PortMacFace::MuxFed(mux),
        _ => PortMacFace::Judged(judge_mac_relation_observed(
            peer.and_then(RootPeer::dpni).and_then(|d| d.mac),
            obs.mac,
            declared,
        )),
    };
    let source = carrier_source(arbitration, dpmac, peer);
    let carrier = kernel.carrier(source).map(CarrierReading::from);
    Ok(PortReading {
        observation: obs,
        peer,
        arbitration,
        mac_face,
        carrier,
    })
}

/// One dpseci object's read-only detail surface for the `status --detail` face
/// (dpseci-typestate task 4.1): the pool-observed object ref and plugged/drawn binding state, beside the
/// witnessable [`DpseciDetail`] (restool-parsed queues/priorities and the privileged portal
/// readout). Display-only by construct, like [`PortDetail`] — [`dpseci_details`] gathers it
/// after reconcile and no field here is ever an input to a plan, drift, or assertion
/// (dpseci-typestate design D5).
#[derive(Clone, Debug)]
pub struct DpseciRow {
    /// The `family.ordinal` reference, from the pool observation.
    pub object: ObjectRef,
    /// Whether the object reads back plugged (in its container's allocatable pool).
    pub plugged: bool,
    /// Whether a consumer draws the object (the pool-census binding signal).
    pub drawn: bool,
    /// The witnessable detail: queue counts, tx priorities, and the portal readout.
    pub detail: DpseciDetail,
}

/// Gathers the read-only dpseci detail rows for one container (dpseci-typestate task 4.1),
/// mirroring [`port_details`]: it lists the container's dpseci objects and their plugged/drawn
/// state through [`McControl::observe_pool`] (as the other pool rows do), then reads each
/// object's witnessable detail through [`McControl::observe_dpseci`]. The portal half is
/// honestly [`Unobservable`](dpaa2_api::contract::DpseciPortalReadout::Unobservable) on an
/// unprivileged run, never an error, so
/// this read exits zero (dpseci-typestate design D5).
///
/// Display-only by construct: it runs after reconcile and feeds only the detail render — never
/// an input to the plan the exit code gates on.
///
/// # Errors
/// Propagates a backend read failure ([`McControl::observe_pool`] or
/// [`McControl::observe_dpseci`]).
pub fn dpseci_details<M: McControl>(mc: &M, container: DprcId) -> Result<Vec<DpseciRow>, Error> {
    mc.observe_pool(Some(container), Family::Dpseci)?
        .into_iter()
        .map(|row| {
            let detail = mc.observe_dpseci(container, row.object)?;
            Ok(DpseciRow {
                object: row.object,
                plugged: row.plugged,
                drawn: row.drawn,
                detail,
            })
        })
        .collect()
}

/// One dpsw object's read-only detail surface for the `status --detail` face
/// (dpsw-typestate task 5.1): the pool-observed object ref and plugged/drawn binding state, beside
/// the witnessable [`DpswDetail`] (the `dpsw info` attributes, decoded options, and the per-interface
/// endpoint/link/taildrop/counter table). Display-only by construct, like [`DpseciRow`] —
/// [`dpsw_details`] gathers it after reconcile and no field here is ever an input to a plan,
/// drift, or assertion (dpsw-typestate design D6).
#[derive(Clone, Debug)]
pub struct DpswRow {
    /// The `family.ordinal` reference, from the pool observation.
    pub object: ObjectRef,
    /// Whether the object reads back plugged (in its container's allocatable pool).
    pub plugged: bool,
    /// Whether a consumer draws the object (the pool-census binding signal).
    pub drawn: bool,
    /// The witnessable detail: attributes, decoded options, and the per-interface table.
    pub detail: DpswDetail,
}

/// Gathers the read-only dpsw detail rows for one container (dpsw-typestate task 5.1),
/// mirroring [`dpseci_details`]: it lists the container's dpsw objects and their plugged/drawn
/// state through [`McControl::observe_pool`], then reads each object's witnessable detail through
/// [`McControl::observe_dpsw`]. Any absent line is the honest-unknown face in the [`DpswDetail`],
/// never an error, so this read exits zero (dpsw-typestate design D6).
///
/// Display-only by construct: it runs after reconcile and feeds only the detail render — never an
/// input to the plan the exit code gates on (provisioning-cli spec "Link and counters are
/// display-only").
///
/// # Errors
/// Propagates a backend read failure ([`McControl::observe_pool`] or [`McControl::observe_dpsw`]).
pub fn dpsw_details<M: McControl>(mc: &M, container: DprcId) -> Result<Vec<DpswRow>, Error> {
    mc.observe_pool(Some(container), Family::Dpsw)?
        .into_iter()
        .map(|row| {
            let detail = mc.observe_dpsw(container, row.object)?;
            Ok(DpswRow {
                object: row.object,
                plugged: row.plugged,
                drawn: row.drawn,
                detail,
            })
        })
        .collect()
}

/// One dpdmux object's read-only detail surface for the `status --detail` face
/// (dpdmux-typestate task 6.1), the [`DpswRow`] sibling: the pool-observed object ref and
/// plugged/drawn state beside the witnessable [`DpdmuxDetail`]. Display-only by construct —
/// no field here is ever an input to a plan, drift, or assertion (provisioning-cli delta
/// "Status detail carries the read-only demux row").
#[derive(Clone, Debug)]
pub struct DemuxRow {
    /// The `family.ordinal` reference, from the pool observation.
    pub object: ObjectRef,
    /// Whether the object reads back plugged (in its container's allocatable pool).
    pub plugged: bool,
    /// Whether a consumer draws the object (the pool-census binding signal).
    pub drawn: bool,
    /// The witnessable detail: cfg, decoded options, and the per-interface table.
    pub detail: DpdmuxDetail,
}

/// Gathers the read-only dpdmux detail rows for one container (dpdmux-typestate task 6.1),
/// mirroring [`dpsw_details`]: [`McControl::observe_pool`] lists the objects, then
/// [`McControl::observe_dpdmux`] reads each detail. An absent line is the honest-unknown face
/// in the [`DpdmuxDetail`], never an error, so this read exits zero.
///
/// # Errors
/// Propagates a backend read failure ([`McControl::observe_pool`] or [`McControl::observe_dpdmux`]).
pub fn dpdmux_details<M: McControl>(mc: &M, container: DprcId) -> Result<Vec<DemuxRow>, Error> {
    mc.observe_pool(Some(container), Family::Dpdmux)?
        .into_iter()
        .map(|row| {
            let detail = mc.observe_dpdmux(container, row.object)?;
            Ok(DemuxRow {
                object: row.object,
                plugged: row.plugged,
                drawn: row.drawn,
                detail,
            })
        })
        .collect()
}

/// Maps each dpmac that sits on a demux uplink to that demux — the [`port_details`] feed
/// (dpdmux-typestate task 6.1). Only interface 0 ([`UPLINK_IF`]) read back
/// `Connected(dpmac.X)` counts; a downlink, a non-dpmac peer, or an unobservable uplink
/// contributes nothing.
#[must_use]
pub fn mux_uplinks(rows: &[DemuxRow]) -> BTreeMap<DpmacId, ObjectRef> {
    rows.iter()
        .filter_map(|r| match r.detail.ifaces.get(&UPLINK_IF).map(|i| &i.face) {
            Some(DpswIfFace::Connected(peer)) if peer.family() == Family::Dpmac => {
                Some((DpmacId::new(peer.ordinal()), r.object))
            }
            _ => None,
        })
        .collect()
}

impl fmt::Display for StatusReport {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for p in &self.ports {
            let netdev = p.netdev.as_deref().unwrap_or("-");
            writeln!(
                f,
                "{dpmac:>10}  {name:<12}  {lifecycle:<10}  netdev={netdev}",
                dpmac = p.dpmac.to_string(),
                name = p.name.as_str(),
                lifecycle = format!("{:?}", p.lifecycle),
            )?;
        }
        if self.plan.is_converged() && !self.plan.has_divergence() {
            writeln!(f, "state: converged")?;
        } else {
            writeln!(
                f,
                "state: diverged ({} pending, {} drift, {} assert-mismatch)",
                self.plan.transitions.len(),
                self.plan.drift.len(),
                self.plan.assertions.len(),
            )?;
        }
        Ok(())
    }
}
