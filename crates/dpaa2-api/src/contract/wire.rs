//! The wire-primitive port (mc-portal-backend design D16).
//!
//! [`McControl`](crate::contract::McControl) is the intent port: its verbs are composites
//! choreographed for convergence (a create stamps and plugs, a destroy syncs). Board suites
//! assert the states in between, so they need one model-action-granular step at a time.
//! [`WireControl`] is that port: one [`Primitive`] in, a typed outcome plus auxiliary raw
//! evidence out. Conformance is never judged on the outcome — the read-back decides
//! (the DPNI-I6/DPMAC-I8 law); the outcome and evidence are what the transcript keeps.

use crate::core::error::Error;
use crate::core::family::Family;
use crate::core::model::{DpniId, DprcId, Endpoint, MacAddr, ObjectRef};
use crate::core::types::ConstructName;
use crate::families::dpdmux::DpdmuxCfg;
use crate::families::dpni::DpniCfg;
use crate::families::dpsw::DpswCfg;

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
    /// A dpdmux's create block; the portal refuses the fields its create has no slot for
    /// (ruling R5 on bead dpaa2-controlplane-teb.8, applied on bead dpaa2-controlplane-teb.10).
    Dpdmux(DpdmuxCfg),
}

impl CreateShape {
    /// The family whose create the shape parameterizes.
    #[must_use]
    pub const fn family(&self) -> Family {
        match self {
            Self::Dpni(_) => Family::Dpni,
            Self::Dpsw(_) => Family::Dpsw,
            Self::Dpdmux(_) => Family::Dpdmux,
        }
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
