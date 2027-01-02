//! The wire-primitive port (mc-portal-backend design D16).
//!
//! [`McControl`](crate::contract::McControl) is the intent port: its verbs are composites
//! choreographed for convergence (a create stamps and plugs, a destroy syncs). Board suites
//! assert the states in between, so they need one model-action-granular step at a time.
//! [`WireControl`] is that port: one [`Primitive`] in, a typed outcome plus auxiliary raw
//! evidence out. Conformance is never judged on the outcome — the read-back decides
//! (the DPNI-I6/DPMAC-I8 law); the outcome and evidence are what the transcript keeps.

use std::collections::BTreeMap;

use crate::contract::mc::{DpdmuxDetail, DpswIfFace};
use crate::core::error::Error;
use crate::core::family::Family;
use crate::core::model::{DpniId, DprcId, Endpoint, MacAddr, ObjectRef};
use crate::core::types::ConstructName;
use crate::families::dpci::{self, DpciPair};
use crate::families::dpdcei::{self, DpdceiCfg};
use crate::families::dpdmai::{self, DpdmaiCfg};
use crate::families::dpdmux::DpdmuxCfg;
use crate::families::dpio::{DpioCfg, Priorities};
use crate::families::dpni::DpniCfg;
use crate::families::dprtc;
use crate::families::dpseci::DpseciCfg;
use crate::families::dpsw::{CounterReadout, DpswCfg, IfLinkState};

/// Raw restool create flags a committed suite plan states verbatim (mc-portal-backend design D16). Only the
/// restool backend can carry them; any other backend refuses a create that names them,
/// typed, rather than parse or drop them (bead dpaa2-controlplane-lah.22.3).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RestoolCreateFlags(Vec<String>);

impl RestoolCreateFlags {
    /// Wraps the flags exactly as the plan states them.
    #[must_use]
    pub fn new(flags: Vec<String>) -> Self {
        Self(flags)
    }

    /// The flags, in plan order.
    #[must_use]
    pub fn as_slice(&self) -> &[String] {
        &self.0
    }
}

/// The typed create block one family's create carries, closed per family
/// (portal-carried-surface design D4; ruling R2 on bead dpaa2-controlplane-teb.8). A create
/// states either a shape or restool flags, never both.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CreateShape {
    /// A dpni's create block; each backend resolves an unsized `num_queues` itself.
    Dpni(DpniCfg),
    /// A dpsw's create block; the portal refuses the fields its create has no slot for
    /// (ruling R5 on bead dpaa2-controlplane-teb.8, applied on bead dpaa2-controlplane-teb.9).
    Dpsw(DpswCfg),
    /// A dpdmux's create block; the hal create carries its default interface
    /// (`fsl_dpdmux_cmd.h`:95).
    Dpdmux(DpdmuxCfg),
    /// A dpseci's create block; the hal create carries its options and the priorities of
    /// queues 9 to 16 (`fsl_dpseci_cmd.h`:75-83, bead dpaa2-controlplane-x4h).
    Dpseci(DpseciCfg),
    /// A dpbp's create, which takes no operands (ruling R-3.6-1 on bead
    /// dpaa2-controlplane-teb.12).
    Dpbp,
    /// A dpmcp's create, which takes no operands the reconciler sets (ruling R-3.6-1 on bead
    /// dpaa2-controlplane-teb.12).
    Dpmcp,
    /// A dpcon's create, its sole operand the priority count, carried whole by both backends
    /// (rulings R-3.6-1 and R-3.6-2 on bead dpaa2-controlplane-teb.12).
    Dpcon(Priorities),
    /// A dpio's create, its operands the channel mode and the priority count, both carried
    /// whole (`docs/baseline/dpio.md` "Option inventory").
    Dpio(DpioCfg),
    /// A dpci's create, its sole operand the priority count; it carries no options word,
    /// which every flib discards (DPCI-I2; tier-c-families design D4).
    Dpci(crate::families::dpci::Priorities),
    /// A dpdcei's create block, engine and priority both explicit (tier-c-families design D8).
    Dpdcei(DpdceiCfg),
    /// A dpdmai's create block, `num_queues` always explicit (DPDMAI-I5;
    /// tier-c-families design D8).
    Dpdmai(DpdmaiCfg),
    /// A dprtc's create, which takes no operands (`docs/baseline/dprtc.md` "Attribute
    /// mutability"; tier-c-families design D8).
    Dprtc,
    /// A dpdbg's create, root-pinned with id 0 marshalled: restool's own create pins both
    /// (`restool/dpdbg_commands.c` `cmd_dpdbg_create`; tier-c-families design D8).
    Dpdbg,
}

impl CreateShape {
    /// The family whose create the shape parameterizes.
    #[must_use]
    pub const fn family(&self) -> Family {
        match self {
            Self::Dpni(_) => Family::Dpni,
            Self::Dpsw(_) => Family::Dpsw,
            Self::Dpdmux(_) => Family::Dpdmux,
            Self::Dpseci(_) => Family::Dpseci,
            Self::Dpbp => Family::Dpbp,
            Self::Dpmcp => Family::Dpmcp,
            Self::Dpcon(_) => Family::Dpcon,
            Self::Dpio(_) => Family::Dpio,
            Self::Dpci(_) => Family::Dpci,
            Self::Dpdcei(_) => Family::Dpdcei,
            Self::Dpdmai(_) => Family::Dpdmai,
            Self::Dprtc => Family::Dprtc,
            Self::Dpdbg => Family::Dpdbg,
        }
    }
}

impl DpciPair {
    /// The two ends' create shapes, equal by construction (V-DPCI-2 unknown 5).
    #[must_use]
    pub const fn shapes(self) -> [CreateShape; 2] {
        [
            CreateShape::Dpci(self.priorities()),
            CreateShape::Dpci(self.priorities()),
        ]
    }
}

/// One wire-primitive step: the single MC-side mutation a model action takes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Primitive {
    /// Creates a child container under `parent`; it reads back unplugged.
    CreateContainer {
        /// The parent container.
        parent: DprcId,
        /// A plan's verbatim override, else the backend's own defaults.
        flags: Option<RestoolCreateFlags>,
    },
    /// Creates one object of `family` in `container`, unlabelled and unplugged.
    Create {
        /// The created object's family.
        family: Family,
        /// The container the object is created in.
        container: DprcId,
        /// A plan's verbatim override, else the backend's own defaults.
        flags: Option<RestoolCreateFlags>,
        /// The typed create block, else the backend's own defaults; exclusive with `flags`.
        shape: Option<CreateShape>,
    },
    /// Rewrites an unplugged dpni's MAC address.
    SetMac {
        /// The dpni.
        dpni: DpniId,
        /// The new address.
        mac: MacAddr,
    },
    /// Moves `object` from `parent` down into its direct child `child` (ADR-0007).
    Assign {
        /// The current holder.
        parent: DprcId,
        /// The moved object.
        object: ObjectRef,
        /// The destination, a direct child of `parent`.
        child: DprcId,
    },
    /// Moves `object` from `child` up to its parent `parent` (ADR-0007).
    Unassign {
        /// The destination, the parent of `child`.
        parent: DprcId,
        /// The moved object.
        object: ObjectRef,
        /// The current holder.
        child: DprcId,
    },
    /// Sets the plugged state of `object` in its holding `container`.
    SetPlugged {
        /// The holding container.
        container: DprcId,
        /// The object.
        object: ObjectRef,
        /// Plugged (`true`) or unplugged.
        plugged: bool,
    },
    /// Connects two endpoints, issued on the `ancestor` container's handle.
    Connect {
        /// The container whose handle carries the topology change.
        ancestor: DprcId,
        /// The first endpoint.
        a: Endpoint,
        /// The second endpoint.
        b: Endpoint,
    },
    /// Removes the whole edge `endpoint` sits on, issued on `ancestor`'s handle.
    Disconnect {
        /// The container whose handle carries the topology change.
        ancestor: DprcId,
        /// Either end of the edge.
        endpoint: Endpoint,
    },
    /// Rescans the root bus (DPRC-I6: a rescan is not visibility).
    Rescan,
    /// Locks or unlocks a container.
    SetLocked {
        /// The container.
        container: DprcId,
        /// Locked (`true`) or unlocked.
        locked: bool,
    },
    /// Stamps `label` on `object` in its holding `container`, a dprc verb on the
    /// container's handle (portal-carried-surface design D4).
    SetLabel {
        /// The holding container.
        container: DprcId,
        /// The labelled object.
        object: ObjectRef,
        /// The construct name the object carries.
        label: ConstructName,
    },
    /// Destroys one object.
    Destroy {
        /// The destroyed object.
        object: ObjectRef,
    },
}

/// What a carried primitive did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Applied {
    /// The step completed with nothing to name.
    Done,
    /// The step created this object.
    Created(ObjectRef),
}

/// One raw restool invocation, verbatim: the findings-grade refusal text lives here
/// (mc-portal-backend design D16). A restool primitive may be several invocations — the portal-open retry
/// re-runs the identical command — so each attempt is its own entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RestoolInvocation {
    /// The argv after the binary name.
    pub argv: Vec<String>,
    /// Captured standard output.
    pub stdout: String,
    /// Captured standard error.
    pub stderr: String,
    /// The exit code, `None` on signal death.
    pub code: Option<i32>,
}

/// Auxiliary evidence a backend surfaces beside the typed outcome. Per backend, because
/// a restool primitive is one process run, not one MC frame (mc-portal-backend design D16).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Evidence {
    /// A restool process run.
    Restool(RestoolInvocation),
    /// A portal refusal's facts.
    Portal(PortalRefusal),
}

/// The facts of one portal refusal in neutral terms (mc-portal-backend design D16),
/// enough for the portal backend to re-derive its typed refusal by static
/// disambiguation (mc-portal-backend design D9). The firmware status candidates an
/// errno stands for are re-derived from it, never carried, so they cannot disagree
/// with it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PortalRefusal {
    /// The errno a failed ioctl returned; `None` when the ioctl answered or nothing was
    /// sent (a capability preflight or a cited client guard refused first).
    pub errno: Option<i32>,
    /// The firmware's own status byte, when an answer frame carried one.
    pub status: Option<u8>,
    /// Whether the process held the verb's required capabilities, when the refusal's
    /// typing depends on it; `None` when it does not.
    pub capability_held: Option<bool>,
    /// The cited restool client guard's message, when a guard refused before sending.
    pub guard: Option<String>,
}

/// A primitive's typed outcome and its evidence. `outcome` nests: the outer `Err` is a
/// transport failure (nothing decided), the inner `Err` the backend's typed refusal.
#[derive(Debug)]
pub struct Actuated {
    /// The typed outcome — auxiliary, never the verdict.
    pub outcome: Result<Result<Applied, Error>, Error>,
    /// The raw evidence, in issue order.
    pub evidence: Vec<Evidence>,
}

/// The wire-primitive port: one model-action-granular step per call (mc-portal-backend design D16).
pub trait WireControl {
    /// Takes `step` and reports what happened. Never panics on a refusal: refusals are
    /// outcomes, carried with their evidence.
    fn actuate(&self, step: &Primitive) -> Actuated;
}

impl<B: WireControl + ?Sized> WireControl for &B {
    fn actuate(&self, step: &Primitive) -> Actuated {
        B::actuate(*self, step)
    }
}

/// One wire read: the single family's MC-side read a dispatch-composed observe takes, the
/// read twin of [`Primitive`] (portal-carried-surface design D4). The dispatch routes each
/// probe by [`Probe::family`], so a composed observe never reads a family's facts on a
/// backend the ledger has not flipped for it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Probe {
    /// A dpdmux's attributes, read on its own handle.
    DpdmuxAttributes {
        /// The dpdmux.
        dpdmux: ObjectRef,
    },
    /// An object's plugged bit and the far end of each interface `0..interfaces`: dprc
    /// verbs, the row walk and the connection lookup.
    DprcFacts {
        /// The object.
        object: ObjectRef,
        /// How many interfaces to look up, the uplink included.
        interfaces: u32,
    },
    /// Each interface's own readout on a dpdmux's handle: max frame length and counters.
    /// restool skips an unconnected uplink, so `skip_uplink` leaves interface 0 unread.
    DpdmuxPorts {
        /// The dpdmux.
        dpdmux: ObjectRef,
        /// How many interfaces to read, the uplink included.
        interfaces: u32,
        /// Whether interface 0 is an unconnected uplink.
        skip_uplink: bool,
    },
    /// A dpci's attributes. The three dpci probes each project one part of restool's one
    /// `dpci info` spawn, as the dpdmux probes do (tier-c-families design D8).
    DpciAttributes {
        /// The dpci.
        dpci: ObjectRef,
    },
    /// A dpci's far end and that peer's priorities.
    DpciPeer {
        /// The dpci.
        dpci: ObjectRef,
    },
    /// A dpci's link state.
    DpciLinkState {
        /// The dpci.
        dpci: ObjectRef,
    },
    /// A dpdcei's attributes.
    DpdceiAttributes {
        /// The dpdcei.
        dpdcei: ObjectRef,
    },
    /// A dpdmai's attributes.
    DpdmaiAttributes {
        /// The dpdmai.
        dpdmai: ObjectRef,
    },
    /// A dprtc's attributes.
    DprtcAttributes {
        /// The dprtc.
        dprtc: ObjectRef,
    },
}

impl Probe {
    /// The family whose verbs carry the read.
    #[must_use]
    pub const fn family(&self) -> Family {
        match self {
            Self::DpdmuxAttributes { .. } | Self::DpdmuxPorts { .. } => Family::Dpdmux,
            Self::DprcFacts { .. } => Family::Dprc,
            Self::DpciAttributes { .. } | Self::DpciPeer { .. } | Self::DpciLinkState { .. } => {
                Family::Dpci
            }
            Self::DpdceiAttributes { .. } => Family::Dpdcei,
            Self::DpdmaiAttributes { .. } => Family::Dpdmai,
            Self::DprtcAttributes { .. } => Family::Dprtc,
        }
    }
}

/// The far end of one interface, as the connection lookup reads it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PortFace {
    /// The connection face.
    pub face: DpswIfFace,
    /// The link state, `None` when unreadable.
    pub link: Option<IfLinkState>,
}

/// One interface's own readout.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PortReadout {
    /// The max frame length, `None` when unread.
    pub max_frame_length: Option<u32>,
    /// The vocabulary-checked counters.
    pub counters: CounterReadout,
}

/// What a carried probe read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Readback {
    /// The attribute half of a [`DpdmuxDetail`]: `plugged` is `None` and `ifaces` empty.
    DpdmuxAttributes(DpdmuxDetail),
    /// The dprc facts of an object.
    DprcFacts {
        /// The plugged bit of the object's row, `None` when unreadable.
        plugged: Option<bool>,
        /// The far end of each interface, keyed by index.
        ports: BTreeMap<u32, PortFace>,
    },
    /// Each interface's own readout, keyed by index.
    DpdmuxPorts(BTreeMap<u32, PortReadout>),
    /// A dpci's attributes.
    DpciAttributes(dpci::DpciAttributes),
    /// A dpci's far end, `None` when unreadable.
    DpciPeer(Option<dpci::DpciPeer>),
    /// Whether a dpci's link is up, `None` when unreadable: `link status:` prints 0 down,
    /// 1 up, anything else an error state (`restool/dpci_commands.c`:343-346).
    DpciLinkState(Option<bool>),
    /// A dpdcei's attributes.
    DpdceiAttributes(dpdcei::DpdceiAttributes),
    /// A dpdmai's attributes.
    DpdmaiAttributes(dpdmai::DpdmaiAttributes),
    /// A dprtc's attributes.
    DprtcAttributes(dprtc::DprtcAttributes),
}

/// The wire-read port: one family's read per call (portal-carried-surface design D4).
pub trait WireRead {
    /// Takes `probe` and returns what it read.
    ///
    /// # Errors
    /// The backend's typed refusal, or [`Error::NotCarried`] for a probe it cannot carry.
    fn read(&self, probe: &Probe) -> Result<Readback, Error>;
}

impl<B: WireRead + ?Sized> WireRead for &B {
    fn read(&self, probe: &Probe) -> Result<Readback, Error> {
        B::read(*self, probe)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::families::{dpci, dpdcei, dpdmai};

    #[test]
    fn tier_c_probes_name_their_family() {
        let object = ObjectRef::new(Family::Dpci, 0);
        for (probe, family) in [
            (Probe::DpciAttributes { dpci: object }, Family::Dpci),
            (Probe::DpciPeer { dpci: object }, Family::Dpci),
            (Probe::DpciLinkState { dpci: object }, Family::Dpci),
            (Probe::DpdceiAttributes { dpdcei: object }, Family::Dpdcei),
            (Probe::DpdmaiAttributes { dpdmai: object }, Family::Dpdmai),
            (Probe::DprtcAttributes { dprtc: object }, Family::Dprtc),
        ] {
            assert_eq!(probe.family(), family);
        }
    }

    #[test]
    fn tier_c_shapes_name_their_family() {
        let dpdcei = DpdceiCfg {
            engine: dpdcei::Engine::Compression,
            priority: dpdcei::Priority::new(1).expect("in range"),
        };
        let dpdmai = DpdmaiCfg {
            priorities: [dpdmai::Priority::new(1).expect("in range"); 2],
            num_queues: dpdmai::NumQueues::new(1).expect("in range"),
        };
        for (shape, family) in [
            (
                CreateShape::Dpci(dpci::Priorities::new(1).expect("in range")),
                Family::Dpci,
            ),
            (CreateShape::Dpdcei(dpdcei), Family::Dpdcei),
            (CreateShape::Dpdmai(dpdmai), Family::Dpdmai),
            (CreateShape::Dprtc, Family::Dprtc),
            (CreateShape::Dpdbg, Family::Dpdbg),
        ] {
            assert_eq!(shape.family(), family);
        }
    }

    /// An asymmetric dpci pair cannot be expressed: the pair admits one priorities value,
    /// so its two ends' shapes are equal (V-DPCI-2 unknown 5).
    #[test]
    fn a_dpci_pair_yields_two_equal_shapes() {
        for v in 1..=2 {
            let priorities = dpci::Priorities::new(v).expect("in range");
            let [a, b] = DpciPair::new(priorities).shapes();
            assert_eq!(a, b);
            assert_eq!(a, CreateShape::Dpci(priorities));
        }
    }
}
