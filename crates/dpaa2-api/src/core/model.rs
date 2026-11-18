//! Backend- and frontend-neutral topology model.
//!
//! The types here describe *what MC objects exist and how they connect*, with no
//! dependency on `restool`, ioctl, `serde`, or any concrete transport. Two graphs
//! are modelled: the operator's [`DesiredTopology`] (intent) and the
//! [`ObservedTopology`] read back from the Management Complex every pass.
//!
//! Identity is anchored on the stable **DPMAC** (design D1; restool-baseline): the operator keys a
//! port by `dpmac.N`, and a managed DPNI's identity is derived from its connection
//! edge to that DPMAC, never from its MC-assigned index.

use core::fmt;
use core::str::FromStr;
use std::collections::{BTreeMap, BTreeSet};

use thiserror::Error;

use crate::core::family::Family;
use crate::core::types::ConstructName;
use crate::intent::compiled::CompiledPlan;
use crate::intent::kernel_tenant;

/// A 48-bit Ethernet MAC address.
///
/// `Ord` is derived (lexicographic over the octets) so a [`MacAddr`] can ride on the
/// fully-ordered [`crate::intent::Port`] the plan keys and sets order (task 3.3); the
/// ordering is incidental, never semantic.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct MacAddr([u8; 6]);

impl MacAddr {
    /// The all-zero address carried by unprovisioned `macN` placeholders (E6).
    pub const ZERO: MacAddr = MacAddr([0; 6]);

    /// Builds a MAC from its six octets. `const` so it can back test fixtures and
    /// named constants.
    #[must_use]
    pub const fn new(octets: [u8; 6]) -> Self {
        Self(octets)
    }

    /// The six octets, most-significant first.
    #[must_use]
    pub const fn octets(&self) -> [u8; 6] {
        self.0
    }

    /// Returns `true` for the all-zero placeholder address.
    #[must_use]
    pub fn is_zero(&self) -> bool {
        *self == Self::ZERO
    }
}

impl From<[u8; 6]> for MacAddr {
    fn from(octets: [u8; 6]) -> Self {
        Self(octets)
    }
}

/// Error returned when a MAC address string is malformed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MacParseError;

impl fmt::Display for MacParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("malformed MAC address")
    }
}

impl std::error::Error for MacParseError {}

impl FromStr for MacAddr {
    type Err = MacParseError;

    /// Parses a colon- or hyphen-separated 6-octet MAC address.
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let sep = if s.contains(':') { ':' } else { '-' };
        let mut octets = [0u8; 6];
        let mut count = 0usize;
        for part in s.split(sep) {
            if count == 6 || part.len() != 2 {
                return Err(MacParseError);
            }
            octets[count] = u8::from_str_radix(part, 16).map_err(|_| MacParseError)?;
            count += 1;
        }
        if count == 6 {
            Ok(MacAddr(octets))
        } else {
            Err(MacParseError)
        }
    }
}

impl fmt::Display for MacAddr {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let o = &self.0;
        write!(
            f,
            "{:02x}:{:02x}:{:02x}:{:02x}:{:02x}:{:02x}",
            o[0], o[1], o[2], o[3], o[4], o[5]
        )
    }
}

impl fmt::Debug for MacAddr {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "MacAddr({self})")
    }
}

/// Stable anchor for a DPMAC object, e.g. `dpmac.3`.
///
/// DPMAC indices are fixed by the board's DPC and never renumber, which is why the
/// whole model keys on them.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct DpmacId(u32);

impl DpmacId {
    /// Wraps a raw MC index.
    #[must_use]
    pub const fn new(index: u32) -> Self {
        Self(index)
    }

    /// The raw MC index. Prefer [`Display`](fmt::Display) (`dpmac.N`) for output;
    /// this is the last-resort accessor for arithmetic or map keys.
    #[must_use]
    pub const fn into_inner(self) -> u32 {
        self.0
    }
}

impl From<u32> for DpmacId {
    fn from(index: u32) -> Self {
        Self(index)
    }
}

impl fmt::Display for DpmacId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "dpmac.{}", self.0)
    }
}

impl fmt::Debug for DpmacId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{self}")
    }
}

/// Identity of an observed DPNI object, e.g. `dpni.7`.
///
/// The index is MC-assigned at creation and may change across reboots; it is used
/// only to *address* an already-observed object, never to match intent.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct DpniId(u32);

impl DpniId {
    /// Wraps a raw MC index.
    #[must_use]
    pub const fn new(index: u32) -> Self {
        Self(index)
    }

    /// The raw MC index. Prefer [`Display`](fmt::Display) (`dpni.N`) for output;
    /// this is the last-resort accessor for arithmetic or map keys.
    #[must_use]
    pub const fn into_inner(self) -> u32 {
        self.0
    }
}

impl From<u32> for DpniId {
    fn from(index: u32) -> Self {
        Self(index)
    }
}

impl fmt::Display for DpniId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "dpni.{}", self.0)
    }
}

impl fmt::Debug for DpniId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{self}")
    }
}

/// Identity of a DPRC container object, e.g. `dprc.2`.
///
/// The addressing handle a child container is re-observed by after `dprc create`
/// returns it (`docs/baseline/dprc.md` "create details": the create returns the child
/// id). Mirrors [`DpniId`]/[`DpmacId`] — an MC-assigned index used only to address an
/// object, never to match intent — and is the operand of the container-level verbs
/// (`destroy`/`set-locked`/`assign`'s parent and child).
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct DprcId(u32);

impl DprcId {
    /// The fsl-mc root container, `dprc.1` — the parent a consumer's child DPRC is
    /// created under ([`Container::Root`](crate::intent::compiled::Container); `docs/baseline/dprc.md`
    /// "Intent mapping"). The one placement the container-only convergence path targets.
    pub const ROOT: Self = Self(1);

    /// Wraps a raw MC index.
    #[must_use]
    pub const fn new(index: u32) -> Self {
        Self(index)
    }

    /// The raw MC index. Prefer [`Display`](fmt::Display) (`dprc.N`) for output;
    /// this is the last-resort accessor for arithmetic or map keys.
    #[must_use]
    pub const fn into_inner(self) -> u32 {
        self.0
    }
}

impl From<u32> for DprcId {
    fn from(index: u32) -> Self {
        Self(index)
    }
}

impl fmt::Display for DprcId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "dprc.{}", self.0)
    }
}

impl fmt::Debug for DprcId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{self}")
    }
}

/// A concrete board object reference — a `family.ordinal` token such as `dpbp.0`.
///
/// The operand of the container `assign`/`unassign` verbs, which move or plug an
/// arbitrary resident named by this token (`docs/baseline/dprc.md` "Command surface":
/// `assign <container> --object=<o>`). A name-typed value, so a newtype carrying the
/// [`Family`] and ordinal rather than a bare `String`; it renders to the restool token
/// only at the shim boundary (crate rule: name slots use api newtypes).
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ObjectRef {
    family: Family,
    ordinal: u32,
}

impl ObjectRef {
    /// Builds a reference to `family.ordinal`.
    #[must_use]
    pub const fn new(family: Family, ordinal: u32) -> Self {
        Self { family, ordinal }
    }

    /// The referenced object's family.
    #[must_use]
    pub const fn family(self) -> Family {
        self.family
    }

    /// The referenced object's ordinal.
    #[must_use]
    pub const fn ordinal(self) -> u32 {
        self.ordinal
    }
}

impl fmt::Display for ObjectRef {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}", self.family, self.ordinal)
    }
}

impl fmt::Debug for ObjectRef {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{self}")
    }
}

/// One end of a connection edge: an object, interface-qualified on the multi-port
/// families (`dpsw.0.1`, `dpdmux.0.1`; ADR-0022). `None` names the object's sole or
/// default interface and renders as the bare object token (mc-portal-backend design D16).
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Endpoint {
    object: ObjectRef,
    interface: Option<u32>,
}

impl Endpoint {
    /// Builds an endpoint on `object`, at `interface` when the family is multi-port.
    #[must_use]
    pub const fn new(object: ObjectRef, interface: Option<u32>) -> Self {
        Self { object, interface }
    }

    /// The endpoint's object.
    #[must_use]
    pub const fn object(self) -> ObjectRef {
        self.object
    }

    /// The interface index, `None` for the bare object.
    #[must_use]
    pub const fn interface(self) -> Option<u32> {
        self.interface
    }
}

impl fmt::Display for Endpoint {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.interface {
            Some(i) => write!(f, "{}.{i}", self.object),
            None => write!(f, "{}", self.object),
        }
    }
}

impl fmt::Debug for Endpoint {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{self}")
    }
}

/// Provisioning lifecycle of a managed object.
///
/// States are ordered by progress; `reconcile` drives an object from left to right.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug, Hash)]
pub enum Lifecycle {
    /// No object exists for this port yet.
    Absent,
    /// The DPNI object exists but is not connected to its DPMAC.
    Created,
    /// The DPNI is connected to its DPMAC but no netdev has appeared.
    Connected,
    /// `dpaa2-eth` has bound the DPNI and a netdev exists.
    Bound,
}

/// The typed outcome of a per-target `dpaa2-eth` bind probe read-back (mc-backend spec
/// requirement 2): what the kernel state SAYS about a root dpni's bind, judged from two
/// observed facts — the bound driver-name link and the netdev presence — never inferred
/// from the bind write's exit (`docs/baseline/dpio.md` DPIO-I5: the write is not the
/// judgment). A deferral for want of pool companions is a typed observation here, not a
/// swallowed error (`docs/baseline/dpni.md` DPNI-I4, the C1 silent `-EPROBE_DEFER`
/// exhaustion class).
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum BindProbe {
    /// Driver link present AND a netdev present — the probe brought the interface fully
    /// alive. Both facts are read back per-target, never the bind write (DPIO-I5).
    Live {
        /// The Linux netdev name the probe produced.
        netdev: String,
    },
    /// Driver link present but no netdev — the legitimate [`LinkType::Fixed`] absence (no
    /// netdev ever appears), and equally the DPIO-I5 loudness gap where a bound probe need
    /// not be fully functional. The judgment cannot tell those apart; both read as
    /// bound-without-a-netdev.
    BoundNoNetdev,
    /// No driver link, and at least one companion family's kernel-poolable count is 0 — the
    /// probe cannot complete for want of companions. The C1 silent `-EPROBE_DEFER`
    /// exhaustion class (DPNI-I4) made observable through the census, the count-level twin
    /// of the model's disabled `drawSatisfiable` (`core/pools.qnt`). `missing` names the
    /// dry families in the traversal order the caller supplied them.
    Deferred {
        /// The families whose kernel-poolable census cannot satisfy the draw, in order.
        missing: Vec<Family>,
    },
    /// No driver link and no dry family — the bind is nudged or in flight. Indistinguishable
    /// from merely slow by design; the retry deadline is the engine's policy, not this
    /// judgment's.
    Pending,
}

/// Judges a per-target bind probe from its observed facts — pure, dispatches nothing, and
/// destroys or creates no object (mc-backend spec requirement 2: "no object is destroyed or
/// created in response"). The core judges; the adapter only reported the `driver`, the
/// `netdev`, and the per-family kernel-`poolable` counts (design D5; ADR-0003).
///
/// Rules, each read-back never the bind write:
/// - driver present ∧ netdev present ⇒ [`BindProbe::Live`] — both facts per-target (DPIO-I5).
/// - driver present ∧ netdev absent ⇒ [`BindProbe::BoundNoNetdev`] — the [`LinkType::Fixed`]
///   legitimate no-netdev case, and the DPIO-I5 probe-success-≠-full-function loudness gap.
/// - driver absent ∧ some family `poolable` 0 ⇒ [`BindProbe::Deferred`] naming the dry
///   families in the given traversal order — the C1 silent `-EPROBE_DEFER` exhaustion
///   (DPNI-I4; the model's disabled-action twin `drawSatisfiable` in `core/pools.qnt`).
/// - driver absent ∧ no dry family ⇒ [`BindProbe::Pending`] — nudged or in flight.
#[must_use]
pub fn judge_bind_probe(
    driver: Option<&str>,
    netdev: Option<&str>,
    poolable: &[(Family, i64)],
) -> BindProbe {
    if driver.is_some() {
        return match netdev {
            Some(name) => BindProbe::Live {
                netdev: name.to_owned(),
            },
            None => BindProbe::BoundNoNetdev,
        };
    }
    let missing: Vec<Family> = poolable
        .iter()
        .filter(|(_, count)| *count == 0)
        .map(|(family, _)| *family)
        .collect();
    if missing.is_empty() {
        BindProbe::Pending
    } else {
        BindProbe::Deferred { missing }
    }
}

/// Physical link type of a DPMAC (design E1).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum LinkType {
    /// PHY-backed lane: `dpaa2-eth` binds and a netdev appears.
    Phy,
    /// Fixed link: no netdev appears; "provisioned" means merely connected.
    Fixed,
}

/// How a port's MAC address is treated (design D9; ADR-0006, config spec).
///
/// `Ord`/`Hash` are derived so this rides on the fully-ordered, hashable
/// [`crate::intent::Port`] (task 3.3); the ordering is incidental, never semantic.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug, Default)]
pub enum MacMode {
    /// Verify the observed MAC against the declared one; never write (default).
    #[default]
    Assert,
    /// Set the DPNI primary MAC to the declared value.
    Actuate,
}

/// Whether the operator wants this port present or torn down (design D7; ADR-0005).
///
/// A [`DesiredPort`] the compile path builds (design D10 (restool-baseline):
/// `topology.toml → Intent → compile → DesiredTopology → reconcile`) is
/// [`Presence::Present`]. [`Presence::Absent`] combined with `--prune` opts a port
/// into teardown; without prune, a removed port is left in place.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Presence {
    /// The port should exist and be connected.
    #[default]
    Present,
    /// The port should be torn down (only actuated under `--prune`).
    Absent,
}

/// One desired port, keyed by its stable DPMAC anchor.
///
/// Actuatable fields: existence, the connection edge, and (when [`MacMode::Actuate`])
/// the primary MAC. Assert-only fields (e.g. link speed) are verified, never written.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct DesiredPort {
    /// The stable DPMAC this port is anchored to.
    pub dpmac: DpmacId,
    /// The stable interface name the resulting netdev should be renamed to. By ADR-0015
    /// decision 13 the construct name IS the netdev name and the MC label, so this is a
    /// [`ConstructName`], converted only at the serde/CLI boundary.
    pub name: ConstructName,
    /// The port's known/declared MAC, if any.
    pub mac: Option<MacAddr>,
    /// Whether `mac` is asserted or actuated.
    pub mac_mode: MacMode,
    /// Present or (with prune) torn down.
    pub presence: Presence,
    /// Required create-time-only attributes, keyed by attribute name.
    ///
    /// A mismatch against the live object is reported as drift and refused rather
    /// than repaired by destroy-and-recreate (design D8; restool-baseline). The compile path (design
    /// D10; restool-baseline) leaves this empty today; the machinery is exercised directly against the
    /// neutral model.
    pub immutable: BTreeMap<String, String>,
}

impl DesiredPort {
    /// Creates an assert-mode, present port with the given anchor and name.
    #[must_use]
    pub fn new(dpmac: DpmacId, name: impl Into<ConstructName>) -> Self {
        Self {
            dpmac,
            name: name.into(),
            mac: None,
            mac_mode: MacMode::Assert,
            presence: Presence::Present,
            immutable: BTreeMap::new(),
        }
    }
}

/// The reconciler's input: the compiled object plan plus the port-family
/// actuation projection that `reconcile` drives (design D10; restool-baseline).
///
/// This is the reshaped desired value the compiler produces (design D6; ADR-0004): a
/// [`CompiledPlan`] of objects keyed `(tenant, family, ordinal)`, edges, emission
/// order and provenance. `reconcile` executes the one family it has an executor for
/// — the dpni↔dpmac port subset — and (from task 3.6) reports the rest as
/// plan-only, so the actuation attributes it needs per port (name, MAC, mode,
/// presence, immutable) ride on the [`DesiredPort`] projection, which the abstract
/// plan cannot express. The two facets cannot drift on any public path:
/// [`from_ports`](Self::from_ports) and [`push`](Self::push) build the plan facet
/// from the ports by construction, and [`from_parts`](Self::from_parts) refuses a
/// pairing whose plan port-edges and ports disagree ([`FacetMismatch`]).
///
/// It carries no serialization derives (config spec); the northbound
/// [`crate::contract::ConfigSource`] parses into it. The plan's witness-taking constructors
/// are public, so a library user builds one programmatically without an
/// [`crate::intent::Intent`] and reconciles it (design D11; restool-baseline).
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct DesiredTopology {
    plan: CompiledPlan,
    ports: Vec<DesiredPort>,
}

/// Refusal from [`DesiredTopology::from_parts`] when the plan facet and the port
/// projection disagree — the pairing would let the two facets drift (design D11; restool-baseline).
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum FacetMismatch {
    /// A [`DesiredPort`] whose dpmac has no dpni↔dpmac port-edge in the plan.
    #[error("port on {0} has no matching port-edge in the plan")]
    PortWithoutEdge(DpmacId),
    /// A dpni↔dpmac port-edge in the plan whose dpmac has no [`DesiredPort`].
    #[error("port-edge on {0} has no matching port in the projection")]
    EdgeWithoutPort(DpmacId),
}

impl DesiredTopology {
    /// Creates an empty desired topology.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Builds a desired topology from an iterator of ports.
    ///
    /// A port-only file defaults every port to the kernel tenant in root (design
    /// D10; restool-baseline): each port terminates a kernel dpni whose dpni↔dpmac edge is emitted
    /// through the [`crate::intent::Port`] witness path, so the plan facet is built,
    /// not fabricated.
    #[must_use]
    pub fn from_ports(ports: impl IntoIterator<Item = DesiredPort>) -> Self {
        let mut topology = Self::new();
        for port in ports {
            topology.push(port);
        }
        topology
    }

    /// Builds a desired topology from an already-compiled plan and its port-family
    /// actuation projection (design D11; restool-baseline): the seam a compiler or a library user
    /// fills through the plan's witness constructors.
    ///
    /// The two facets must agree, so this constructor is fallible where
    /// [`from_ports`](Self::from_ports) is not: it refuses a pairing in which a
    /// [`DesiredPort`] has no dpni↔dpmac port-edge in the plan, or a plan port-edge
    /// has no port in the projection ([`FacetMismatch`]). Without the check task
    /// 3.6's plan-only reporting could disagree with what `reconcile` actuates.
    ///
    /// # Errors
    ///
    /// Returns [`FacetMismatch`] when the plan's port-edges and the ports do not
    /// name the same set of dpmacs.
    pub fn from_parts(plan: CompiledPlan, ports: Vec<DesiredPort>) -> Result<Self, FacetMismatch> {
        let edge_macs: BTreeSet<DpmacId> = plan
            .edges
            .iter()
            .filter_map(|e| e.port_edge_dpni().map(|(_, dpmac)| dpmac))
            .collect();
        if let Some(port) = ports.iter().find(|p| !edge_macs.contains(&p.dpmac)) {
            return Err(FacetMismatch::PortWithoutEdge(port.dpmac));
        }
        let port_macs: BTreeSet<DpmacId> = ports.iter().map(|p| p.dpmac).collect();
        if let Some(&dpmac) = edge_macs.iter().find(|m| !port_macs.contains(m)) {
            return Err(FacetMismatch::EdgeWithoutPort(dpmac));
        }
        Ok(Self { plan, ports })
    }

    /// Appends a port, extending the plan facet with the port-only dpni and port-edge it
    /// terminates (design D10; restool-baseline; the port-only projection). The dpni takes
    /// kernel *tenancy* (placement + label) but a **bare** MC-default create block — no
    /// consumer is declared here, so there is no option profile to derive, matching
    /// `ls-addni`'s always-default-empty `--options` (`docs/baseline/dpni.md` "Option
    /// inventory"). Consumer-typed option derivation (dpni-typestate design D3) is the
    /// intent-compile path's alone; keeping it out of this projection holds the ADR-0002
    /// isomorphism law against the frozen retro traces.
    pub fn push(&mut self, port: DesiredPort) {
        let ordinal = u32::try_from(self.ports.len() + 1).unwrap_or(u32::MAX);
        // ponytail: num_queues 0 in the port-only projection — the unsized marker the
        // shim maps to its host-derived default; real sizing is the compiler's (task 3.2).
        let kernel = kernel_tenant(0);
        // Kernel tenancy names/places the dpni (ADR-0015 decision 13); its block is bare, not the kernel profile.
        let (dpni, iface) = kernel.port_only_dpni(ordinal, 0, port.name.clone());
        self.plan.order.push(dpni.key().clone());
        self.plan.objects.insert(dpni);
        self.plan.edges.insert(iface.into_port_edge(port.dpmac));
        self.ports.push(port);
    }

    /// All declared ports (the actuation projection `reconcile` drives).
    #[must_use]
    pub fn ports(&self) -> &[DesiredPort] {
        &self.ports
    }

    /// The compiled object plan (design D6; ADR-0004): objects, edges, order, provenance.
    #[must_use]
    pub fn plan(&self) -> &CompiledPlan {
        &self.plan
    }

    /// Returns `true` if `dpmac` is a configured anchor (i.e. within our subgraph).
    #[must_use]
    pub fn owns(&self, dpmac: DpmacId) -> bool {
        self.ports.iter().any(|p| p.dpmac == dpmac)
    }
}

/// An observed DPNI object and everything we read about it in one pass.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct ObservedDpni {
    /// The MC-assigned index of this DPNI.
    pub id: DpniId,
    /// The set-label seam read back from the MC (ADR-0015 decisions 9-10, 13): the
    /// construct name the object carries, or `None` when the label column is empty —
    /// drift, never-written, or wiped by a firmware reset. This is the facet the
    /// identity matcher's [`crate::plan::matcher::BoardObject`] leans on for unanchored
    /// constructs; anchored ports re-associate by their dpmac edge, never the label.
    pub label: Option<ConstructName>,
    /// The DPMAC this DPNI is connected to, if any.
    pub connected_to: Option<DpmacId>,
    /// The DPNI's primary MAC, if readable.
    pub mac: Option<MacAddr>,
    /// The Linux netdev name once `dpaa2-eth` has bound it.
    pub netdev: Option<String>,
    /// Create-time attributes read back from the MC, keyed by attribute name.
    ///
    /// Compared against [`DesiredPort::immutable`] for drift detection.
    pub attributes: BTreeMap<String, String>,
    /// The typed `dpni_attr` read-back, when the shim could map the whole attr block
    /// (dpni-typestate task 4.1; design D4). `None` when the block was absent or
    /// unparsable — the honest gap. This is the typed observation the planner will consume
    /// once the drift wiring lands (openspec change dpni-hardening, bead
    /// dpaa2-controlplane-7fv.2); today the legacy [`attributes`](Self::attributes) path
    /// still judges drift. The asymmetric read-back is mapped to its domain names
    /// (`num_tx_tcs`→`num_tcs`, `num_channels`→`num_ceetm_ch`); write-only `dist_key_size`
    /// is never here.
    pub cfg_observation: Option<crate::families::dpni::DpniObservation>,
}

impl ObservedDpni {
    /// Derives the lifecycle state from what was observed.
    #[must_use]
    pub fn lifecycle(&self) -> Lifecycle {
        match (self.connected_to, &self.netdev) {
            (Some(_), Some(_)) => Lifecycle::Bound,
            (Some(_), None) => Lifecycle::Connected,
            (None, _) => Lifecycle::Created,
        }
    }
}

/// An observed DPMAC object.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct ObservedDpmac {
    /// The stable DPMAC index.
    pub id: DpmacId,
    /// The DPMAC's physical link type.
    pub link_type: LinkType,
    /// The DPMAC's burned-in MAC, readable ahead of provisioning (design D3; ADR-0002).
    pub mac: Option<MacAddr>,
}

/// The state of the MC as read back in a single observation pass.
///
/// Treated as authoritative every pass; nothing here is persisted between runs
/// (design D2; ADR-0002, level-triggered).
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct ObservedTopology {
    /// All DPNI objects the observation surfaced.
    pub dpnis: Vec<ObservedDpni>,
    /// All DPMAC objects the observation surfaced.
    pub dpmacs: Vec<ObservedDpmac>,
}

impl ObservedTopology {
    /// Creates an empty observation.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Finds the DPNI connected to `dpmac` by edge (index-independent matching).
    #[must_use]
    pub fn dpni_connected_to(&self, dpmac: DpmacId) -> Option<&ObservedDpni> {
        self.dpnis.iter().find(|d| d.connected_to == Some(dpmac))
    }

    /// Looks up a DPMAC by its stable id.
    #[must_use]
    pub fn dpmac(&self, dpmac: DpmacId) -> Option<&ObservedDpmac> {
        self.dpmacs.iter().find(|m| m.id == dpmac)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A plan carrying a single kernel dpni terminating a port-edge to `dpmac`.
    fn plan_with_port_edge(dpmac: DpmacId) -> CompiledPlan {
        let kernel = kernel_tenant(1);
        let (dpni, iface) = kernel.dpni(1, 0, "lan0".into());
        let mut plan = CompiledPlan::default();
        plan.order.push(dpni.key().clone());
        plan.objects.insert(dpni);
        plan.edges.insert(iface.into_port_edge(dpmac));
        plan
    }

    #[test]
    fn judge_bind_probe_live_when_driver_and_netdev_present() {
        let probe = judge_bind_probe(Some("fsl_dpaa2_eth"), Some("eth7"), &[]);
        assert_eq!(
            probe,
            BindProbe::Live {
                netdev: "eth7".to_owned()
            }
        );
    }

    #[test]
    fn judge_bind_probe_bound_no_netdev_when_driver_present_netdev_absent() {
        // The LinkType::Fixed legitimate absence, and the DPIO-I5 loudness gap.
        let probe = judge_bind_probe(Some("fsl_dpaa2_eth"), None, &[(Family::Dpbp, 1)]);
        assert_eq!(probe, BindProbe::BoundNoNetdev);
    }

    #[test]
    fn judge_bind_probe_deferred_names_the_dry_families_in_traversal_order() {
        // Two dry families among the four; the missing list keeps the caller's order.
        let poolable = [
            (Family::Dpmcp, 0),
            (Family::Dpbp, 1),
            (Family::Dpcon, 0),
            (Family::Dpio, 2),
        ];
        let probe = judge_bind_probe(None, None, &poolable);
        assert_eq!(
            probe,
            BindProbe::Deferred {
                missing: vec![Family::Dpmcp, Family::Dpcon]
            }
        );
    }

    #[test]
    fn judge_bind_probe_pending_when_driver_absent_and_no_dry_family() {
        let poolable = [(Family::Dpmcp, 1), (Family::Dpbp, 2), (Family::Dpcon, 1)];
        assert_eq!(judge_bind_probe(None, None, &poolable), BindProbe::Pending);
        // A netdev without a driver link is still not live — the driver link is the gate.
        assert_eq!(
            judge_bind_probe(None, Some("eth7"), &poolable),
            BindProbe::Pending
        );
    }

    #[test]
    fn from_parts_accepts_agreeing_facets() {
        let plan = plan_with_port_edge(DpmacId::new(7));
        let ports = vec![DesiredPort::new(DpmacId::new(7), "lan0")];
        let topology = DesiredTopology::from_parts(plan, ports).expect("facets agree on dpmac.7");
        assert_eq!(topology.plan().edges.len(), 1);
        assert_eq!(topology.ports().len(), 1);
    }

    #[test]
    fn from_parts_refuses_a_port_without_its_edge() {
        // The plan facet has no port-edge, so the lone port cannot be actuated.
        let ports = vec![DesiredPort::new(DpmacId::new(7), "lan0")];
        let err = DesiredTopology::from_parts(CompiledPlan::default(), ports).unwrap_err();
        assert_eq!(err, FacetMismatch::PortWithoutEdge(DpmacId::new(7)));
    }

    #[test]
    fn from_parts_refuses_an_edge_without_its_port() {
        // The plan facet carries a port-edge no port in the projection names.
        let plan = plan_with_port_edge(DpmacId::new(7));
        let err = DesiredTopology::from_parts(plan, Vec::new()).unwrap_err();
        assert_eq!(err, FacetMismatch::EdgeWithoutPort(DpmacId::new(7)));
    }
}
