//! The shared error type for backend and config operations.

use std::path::PathBuf;

use thiserror::Error;

use crate::core::family::Family;
use crate::core::model::{DpniId, DprcId, Endpoint, MacAddr, ObjectRef};
use crate::core::types::ConstructName;
use crate::families::pool_lifecycle::{RawDriver, RawLabel};
use crate::families::verbs::VerbFailure;
use crate::families::{dpdmux, dpio, dpni, dpseci, dpsw, pool_lifecycle};
use crate::intent::compiled::BindingRegime;
use crate::plan::dprc::Attribution;
use crate::plan::dpsw::PortOverflow;

/// Errors surfaced by the southbound and northbound ports.
///
/// The pure reconciler itself performs no I/O and does not fail; this type is for
/// the adapters (`McControl`, `KernelControl`, `ConfigSource`) and the shell.
#[derive(Debug, Error)]
#[non_exhaustive]
pub enum Error {
    /// An underlying command or backend invocation failed.
    #[error("backend failure: {0}")]
    Backend(String),

    /// The backend produced output that could not be parsed.
    #[error("failed to parse backend output: {0}")]
    Parse(String),

    /// The configuration was malformed or failed validation.
    #[error("invalid configuration: {0}")]
    Config(String),

    /// An MC firmware command was refused with a non-OK status. Carries the raw MC
    /// status byte for the core to judge — the adapter reports it, it does not classify
    /// (design D4; ADR-0003). The status→cause mapping lives once, core-side, in
    /// [`dprc::Refusal::mc_status`](crate::families::dprc::Refusal::mc_status) and
    /// [`dprc_plan::attribute_mc`](crate::plan::dprc::attribute_mc).
    #[error("MC command refused with status {status:#04x}")]
    McStatus {
        /// The raw MC status byte restool surfaced (e.g. `0x4`/`0x6`/`0x8`).
        status: u8,
    },

    /// restool refused an operation with its own client-side guard, before issuing any
    /// MC command (e.g. the plugged-move guard, `docs/baseline/dprc.md` DPRC-I3).
    /// Kept distinct from [`Error::McStatus`] so the core can attribute it to
    /// [`dprc_plan::Attribution::RestoolClientGuard`](crate::plan::dprc::Attribution::RestoolClientGuard)
    /// (design D4; ADR-0003).
    #[error("restool client-side refusal: {detail}")]
    RestoolGuard {
        /// The restool guard message, verbatim for the operator.
        detail: String,
    },

    /// The MC portal stayed busy for the whole bounded retry window, on either backend.
    /// restool fails at `open()` while a concurrent opener holds the root `/dev/dprc.N`
    /// (V-CONC-1 rev 1; ADR-0006 single-writer); the ioctl path sees `EBUSY` from the
    /// kernel portal or the MC (mc-portal-backend design D9). Either way nothing ran on the
    /// MC, so the backend resent the identical command (ADR-0018 — retry policy lives in
    /// `dpaa2-mc`; bead dpaa2-controlplane-f59); this is the honest give-up once the window
    /// did not clear, never a fabricated MC verdict. Distinct from [`Error::RestoolGuard`]:
    /// a guard is a decided refusal, this is a transient an operator can re-run.
    #[error("MC portal busy after {attempts} attempts: {detail}")]
    PortalBusy {
        /// How many attempts were made before giving up.
        attempts: u32,
        /// The verbatim busy diagnostic (e.g. restool's `open() failed : Invalid argument`).
        detail: String,
    },

    /// The portal refused, but the kernel pre-judged the MC status into an errno and
    /// copied no response back, so whether the firmware or the kernel answered is
    /// undecidable (mc-portal-backend design D9). It stays typed rather than folding into
    /// a backend failure, as the six-verdict precedent in `dpaa2-mc`'s equivalence module
    /// rules for the kernel-vs-firmware pair. Distinct from [`Error::McStatus`], a status
    /// the backend actually surfaced, and from [`Error::PortalBusy`], where nothing was
    /// decided.
    #[error("MC portal refused with errno {errno} and no status copied back")]
    PortalAmbiguous {
        /// The errno the failed portal ioctl returned.
        errno: i32,
        /// The MC status byte the errno statically maps back to, when exactly one does;
        /// re-derived, never copied back.
        status: Option<u8>,
    },

    /// The portal backend does not carry this method yet. Campaign-scoped: the variant
    /// retires when restool demotes (mc-portal-backend design D5).
    #[error("the portal backend does not support `{method}` yet")]
    NotCarried {
        /// The method or method shape that is not carried.
        method: &'static str,
    },

    /// An I/O error occurred.
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),

    /// A child container's kernel bind failed at a sysfs path: the system refused the read or
    /// the write, or the container's device never appeared on the bus, so `path` names the
    /// device node (bead dpaa2-controlplane-zkxr.51).
    #[error("binding {dprc} to its driver failed at {}: {source}", path.display())]
    KernelBind {
        /// The child container being bound.
        dprc: DprcId,
        /// The sysfs path the failed act read or wrote.
        path: PathBuf,
        /// The system's reason.
        source: std::io::Error,
    },

    /// A dpsw create shape the kernel cannot bind, kept typed (nested-cli task 2.3.1; ADR-0014).
    #[error("invalid configuration: {0}")]
    DpswRefusal(dpsw::Refusal),

    /// A dpseci create block restool's parser refuses, kept typed (nested-cli task 2.3.1; ADR-0014).
    #[error("invalid configuration: {0}")]
    DpseciRefusal(dpseci::Refusal),

    /// A dpni create option the MC cannot represent, kept typed (nested-cli task 2.3.1; ADR-0014).
    #[error("invalid configuration: {0}")]
    DeadOption(dpni::DeadOptionRefusal),

    /// A dpio create past its regime's seat ceiling, kept typed (nested-cli task 2.3.1; ADR-0014).
    #[error("invalid configuration: {0}")]
    SeatCeilingExceeded(dpio::SeatCeilingExceeded),

    /// A pool requirement below its drawn count, kept typed (nested-cli task 2.3.1; ADR-0014).
    #[error("invalid configuration: {0}")]
    ShrinkBelowDraw(pool_lifecycle::ShrinkBelowDraw),

    /// A switch member port beyond the created `num_ifs`, kept typed (nested-cli task 2.3.1; ADR-0014).
    #[error("invalid configuration: {0}")]
    SwitchPortOverflow(PortOverflow),

    /// A demux interface offered a peer the connect table refuses (object-mutations task 3.4; ADR-0009).
    #[error("invalid connection: {0}")]
    DemuxIllegalEdge(dpdmux::IllegalEdge),

    /// A demux interface beyond the created downlink count (object-mutations task 3.4).
    #[error("invalid configuration: {0}")]
    DemuxInterfaceOverflow(dpdmux::InterfaceOverflow),

    /// A child DPRC spawn the MC denied, with its attributed cause (nested-cli task 2.3.1; ADR-0014).
    #[error("backend failure: the child DPRC for `{label}` was denied: {attribution}")]
    ContainerDenied {
        /// The denied container's label.
        label: ConstructName,
        /// Why the MC denied it.
        attribution: Attribution,
    },

    /// The kernel driver did not take an interface after its bind, for no reason known.
    #[error("{dpni} is not bound to its driver")]
    InterfaceNotBound {
        /// The interface that stayed unbound.
        dpni: DpniId,
    },

    /// The kernel driver deferred an interface's bind: its container has none free of some
    /// family the driver needs.
    #[error(
        "{dpni} is not bound to its driver; its container has no free {}",
        names(missing)
    )]
    InterfaceBindDeferred {
        /// The interface that stayed unbound.
        dpni: DpniId,
        /// The families its container has none free of; never empty.
        missing: Vec<Family>,
    },

    /// A driver still holds an object after its unbind.
    #[error("{object} is still bound to {} after the unbind", driver.as_str())]
    StillBound {
        /// The object still bound.
        object: ObjectRef,
        /// The driver that holds it.
        driver: RawDriver,
    },

    /// An interface still reads another MAC after the MAC was set.
    #[error("{dpni} reads MAC {read} after it was set to {asked}")]
    MacNotTaken {
        /// The interface whose MAC was set.
        dpni: DpniId,
        /// The MAC the set asked for.
        asked: MacAddr,
        /// The MAC the interface reads.
        read: MacAddr,
    },

    /// An object still reads another label after the label was set.
    #[error("{object} reads label `{}` after it was set to `{asked}`", read.as_str())]
    LabelNotTaken {
        /// The object whose label was set.
        object: ObjectRef,
        /// The label the set asked for.
        asked: ConstructName,
        /// The label the object's listing row reads.
        read: RawLabel,
    },

    /// An object reads another placement after an assign, unassign or plug the board accepted.
    #[error(
        "{object} reads held in {container} and {} after the board accepted its placement",
        if *plugged { "plugged" } else { "unplugged" }
    )]
    PlacementNotTaken {
        /// The object placed.
        object: ObjectRef,
        /// The container that reads holding it.
        container: DprcId,
        /// Whether it reads plugged.
        plugged: bool,
    },

    /// An object does not read connected to the peer after a connect the board accepted.
    #[error("{object} is not connected to {asked} after the board accepted the connect")]
    ConnectionNotTaken {
        /// The object connected, or the interface of a switch or a demux.
        object: Endpoint,
        /// The peer asked for.
        asked: ObjectRef,
    },

    /// An object still reads a peer after a disconnect the board accepted.
    #[error("{object} still reads the peer {peer} after its disconnect was accepted")]
    StillConnected {
        /// The object disconnected, or the interface of a switch or a demux.
        object: Endpoint,
        /// The peer it still reads.
        peer: ObjectRef,
    },

    /// An edge that has no disconnect: only destroying one of its ends removes it (ADR-0009).
    #[error(
        "{object} faces {peer} on an edge with no disconnect; only destroying an end removes it"
    )]
    EdgeDestroyOnly {
        /// The interface asked to disconnect.
        object: Endpoint,
        /// The peer it faces.
        peer: ObjectRef,
    },

    /// A container does not read the driver of its regime after a bind the board accepted.
    #[error("{dprc} is not bound to {} after its bind", asked.driver())]
    DriverNotTaken {
        /// The container bound.
        dprc: DprcId,
        /// The regime whose driver was asked for.
        asked: BindingRegime,
    },

    /// A container does not read the VFIO driver as its override after the override was set.
    #[error("{dprc} still lacks the driver override {} after the set was accepted", asked.driver())]
    DriverOverrideNotTaken {
        /// The container whose override was set.
        dprc: DprcId,
        /// The regime whose driver the override asked for.
        asked: BindingRegime,
    },

    /// A create of a family the board allows one object of, while that object exists.
    #[error("{object} already exists, and no second object of its family can be created")]
    SingleObjectExists {
        /// The object of the family the board already holds.
        object: ObjectRef,
    },

    /// A connect of two dpcis whose priority counts differ, refused before any act (DPCI-I1).
    #[error(
        "{object} carries {priorities} priorities and {peer} carries {peer_priorities}; the two ends of a dpci pair carry one priority count"
    )]
    PriorityCountsDiffer {
        /// The dpci asked to connect.
        object: ObjectRef,
        /// Its priority count.
        priorities: u8,
        /// The dpci it is asked to face.
        peer: ObjectRef,
        /// The peer's priority count.
        peer_priorities: u8,
    },

    /// A connect that names one dpci as both of its ends, refused before any act.
    #[error("{object} cannot be connected to itself")]
    ConnectedToItself {
        /// The dpci named twice.
        object: ObjectRef,
    },

    /// A plug of an object of a family whose kernel driver serves only the objects present at
    /// boot, while that driver already holds one.
    #[error(
        "the kernel's driver already holds {served} and takes no other object of its family until reboot"
    )]
    DriverTakesNoNewObject {
        /// The object of the family the driver already holds.
        served: ObjectRef,
    },

    /// A verb whose act failed after its create act landed: the cause, beside the failed act,
    /// the acts that landed and the object they left. It reads as its cause (change
    /// typed-orchestration).
    #[error("{}", .0.cause)]
    Stopped(Box<VerbFailure>),
}

/// The family names, separated by ", ".
fn names(families: &[Family]) -> String {
    let names: Vec<&str> = families.iter().map(|family| family.as_str()).collect();
    names.join(", ")
}

/// The `Error` variant names, in declaration order, so a caller can map every
/// failure by type (nested-cli task 2.3.1; ADR-0014). Kept honest by the
/// exhaustive `match` in [`Error::name`].
pub const ERROR_VARIANTS: [&str; 35] = [
    "Backend",
    "Parse",
    "Config",
    "McStatus",
    "RestoolGuard",
    "PortalBusy",
    "PortalAmbiguous",
    "NotCarried",
    "Io",
    "KernelBind",
    "DpswRefusal",
    "DpseciRefusal",
    "DeadOption",
    "SeatCeilingExceeded",
    "ShrinkBelowDraw",
    "SwitchPortOverflow",
    "DemuxIllegalEdge",
    "DemuxInterfaceOverflow",
    "ContainerDenied",
    "InterfaceNotBound",
    "InterfaceBindDeferred",
    "StillBound",
    "MacNotTaken",
    "LabelNotTaken",
    "PlacementNotTaken",
    "ConnectionNotTaken",
    "StillConnected",
    "EdgeDestroyOnly",
    "DriverNotTaken",
    "DriverOverrideNotTaken",
    "SingleObjectExists",
    "PriorityCountsDiffer",
    "ConnectedToItself",
    "DriverTakesNoNewObject",
    "Stopped",
];

impl Error {
    /// This variant's name, the same token [`ERROR_VARIANTS`] lists. The exhaustive
    /// `match` ties that list to the enum (ADR-0014); `#[non_exhaustive]` does not
    /// bite here, inside the defining crate.
    #[must_use]
    pub fn name(&self) -> &'static str {
        match self {
            Self::Backend(_) => "Backend",
            Self::Parse(_) => "Parse",
            Self::Config(_) => "Config",
            Self::McStatus { .. } => "McStatus",
            Self::RestoolGuard { .. } => "RestoolGuard",
            Self::PortalBusy { .. } => "PortalBusy",
            Self::PortalAmbiguous { .. } => "PortalAmbiguous",
            Self::NotCarried { .. } => "NotCarried",
            Self::Io(_) => "Io",
            Self::KernelBind { .. } => "KernelBind",
            Self::DpswRefusal(_) => "DpswRefusal",
            Self::DpseciRefusal(_) => "DpseciRefusal",
            Self::DeadOption(_) => "DeadOption",
            Self::SeatCeilingExceeded(_) => "SeatCeilingExceeded",
            Self::ShrinkBelowDraw(_) => "ShrinkBelowDraw",
            Self::SwitchPortOverflow(_) => "SwitchPortOverflow",
            Self::DemuxIllegalEdge(_) => "DemuxIllegalEdge",
            Self::DemuxInterfaceOverflow(_) => "DemuxInterfaceOverflow",
            Self::ContainerDenied { .. } => "ContainerDenied",
            Self::InterfaceNotBound { .. } => "InterfaceNotBound",
            Self::InterfaceBindDeferred { .. } => "InterfaceBindDeferred",
            Self::StillBound { .. } => "StillBound",
            Self::MacNotTaken { .. } => "MacNotTaken",
            Self::LabelNotTaken { .. } => "LabelNotTaken",
            Self::PlacementNotTaken { .. } => "PlacementNotTaken",
            Self::ConnectionNotTaken { .. } => "ConnectionNotTaken",
            Self::StillConnected { .. } => "StillConnected",
            Self::EdgeDestroyOnly { .. } => "EdgeDestroyOnly",
            Self::DriverNotTaken { .. } => "DriverNotTaken",
            Self::DriverOverrideNotTaken { .. } => "DriverOverrideNotTaken",
            Self::SingleObjectExists { .. } => "SingleObjectExists",
            Self::PriorityCountsDiffer { .. } => "PriorityCountsDiffer",
            Self::ConnectedToItself { .. } => "ConnectedToItself",
            Self::DriverTakesNoNewObject { .. } => "DriverTakesNoNewObject",
            Self::Stopped(_) => "Stopped",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plan::dprc::OptionBit;

    /// The list and the enum name a variant the same way, and the list is
    /// duplicate-free — the runtime half of the tie the exhaustive
    /// [`Error::name`] match makes at compile time (ADR-0014).
    #[test]
    fn error_variants_match_the_enum() {
        let sample = Error::Config("c".into());
        assert!(ERROR_VARIANTS.contains(&sample.name()));

        let mut seen = ERROR_VARIANTS.to_vec();
        seen.sort_unstable();
        seen.dedup();
        assert_eq!(seen.len(), ERROR_VARIANTS.len(), "duplicate variant name");
    }

    // Each typed refusal renders the text the old `Config`/`Backend` string carried (nested-cli task 2.3.1).

    #[test]
    fn dpsw_refusal_text_is_unchanged() {
        assert_eq!(
            Error::from(dpsw::Refusal::UnbindableCfg).to_string(),
            "invalid configuration: the switch is kernel-unbindable: the control interface must be enabled, flooding and broadcast must be PER_FDB, and max_fdbs must cover num_ifs"
        );
    }

    #[test]
    fn dpseci_refusal_text_is_unchanged() {
        assert_eq!(
            Error::from(dpseci::Refusal::QueueCountOutOfRange).to_string(),
            "invalid configuration: num-queues outside the restool envelope 1..=16 (DPSECI_MAX_QUEUE_NUM)"
        );
    }

    #[test]
    fn dead_option_text_is_unchanged() {
        let refusal = dpni::DeadOptionRefusal(dpni::Unrepresentable::MaxSenders);
        assert_eq!(
            Error::from(refusal).to_string(),
            "invalid configuration: MaxSenders is unrepresentable: a v9-era create knob absent from the MC v10 create contract; legacy tooling accepts it and leaks a dpni (baseline \"Dead options\" / \"Silent-failure notes\")"
        );
    }

    #[test]
    fn seat_ceiling_text_is_unchanged() {
        let refusal = dpio::SeatCeilingExceeded {
            regime: dpio::SeatRegime::KernelSeat,
            count: 8,
            ceiling: 8,
        };
        assert_eq!(
            Error::from(refusal).to_string(),
            "invalid configuration: KernelSeat seats are at the ceiling 8 (count 8): the extra dpio is refused -ERANGE"
        );
    }

    #[test]
    fn shrink_below_draw_text_is_unchanged() {
        let refusal = pool_lifecycle::ShrinkBelowDraw {
            family: pool_lifecycle::PoolFamily::Dpbp,
            requirement: 1,
            drawn: 2,
        };
        assert_eq!(
            Error::from(refusal).to_string(),
            "invalid configuration: Dpbp requirement 1 is below the drawn count 2: a free-only shrink cannot reach a live consumer"
        );
    }

    #[test]
    fn switch_port_overflow_text_is_unchanged() {
        let overflow = PortOverflow {
            num_ifs: 4,
            offending: [5].into_iter().collect(),
        };
        assert_eq!(
            Error::SwitchPortOverflow(overflow).to_string(),
            "invalid configuration: switch ports {5} are beyond the created num_ifs 4: raise num_ifs or drop the members"
        );
    }

    #[test]
    fn interface_not_bound_text() {
        let error = Error::InterfaceNotBound {
            dpni: DpniId::new(3),
        };
        assert_eq!(error.to_string(), "dpni.3 is not bound to its driver");
    }

    #[test]
    fn interface_bind_deferred_names_the_dry_families() {
        let dry = Error::InterfaceBindDeferred {
            dpni: DpniId::new(3),
            missing: vec![Family::Dpcon, Family::Dpio],
        };
        assert_eq!(
            dry.to_string(),
            "dpni.3 is not bound to its driver; its container has no free dpcon, dpio"
        );
    }

    #[test]
    fn container_denied_text_is_unchanged() {
        let error = Error::ContainerDenied {
            label: "router".into(),
            attribution: Attribution::PermissionGap {
                bit: OptionBit::Alloc,
            },
        };
        assert_eq!(
            error.to_string(),
            "backend failure: the child DPRC for `router` was denied: permission gap: the allocation option is withheld"
        );
    }
}
