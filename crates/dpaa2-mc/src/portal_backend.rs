//! The portal-backed [`McControl`] (mc-portal-backend design D13).
//!
//! Reads ride the census engine in [`crate::portal`]. Writes ride one actuation shape:
//! resolve the container, open its dprc session, run the cited guards and the verbs,
//! and close explicitly. Each family's create recipe and restool's outcome-affecting
//! client guards live in that family's plug, cited to the restool line they mirror;
//! restool's print-only quirks drop. Every method the portal does not carry yet
//! returns one typed [`Error::NotCarried`] refusal.

use std::cell::{Cell, Ref, RefCell};
use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

use dpaa2_api::contract::{
    Actuated, Applied, CreateShape, DpdmuxDetail, DpseciDetail, DpswDetail, DpswIfFace, Evidence,
    McControl, McFirmwareVersion, PortFace, PortReadout, PortalRefusal, Primitive, Probe, Readback,
    WireControl, WireRead,
};
use dpaa2_api::core::error::Error;
use dpaa2_api::core::family::{ALL_FAMILIES, DERIVED_FAMILIES, Family};
use dpaa2_api::core::inventory::Inventory;
use dpaa2_api::core::model::{
    DpmacId, DpniId, DprcId, MacAddr, ObjectRef, ObservedDpmac, ObservedDpni, ObservedTopology,
};
use dpaa2_api::core::types::ConstructName;
use dpaa2_api::families::dpdmux::{DpdmuxCfg, DpdmuxOpt, Method};
use dpaa2_api::families::dpio::{ChannelMode, DpioCfg, Priorities};
use dpaa2_api::families::dpmac::DpmacObservation;
use dpaa2_api::families::dpni::{DpniCfg, DpniOpt, LinkState};
use dpaa2_api::families::dprc::{self, ContainerState, ObservedResident};
use dpaa2_api::families::dpseci::DpseciCfg;
use dpaa2_api::families::dpsw::{
    BroadcastCfg, ComponentType, CounterReadout, DpswCfg, DpswCounterRead, FloodingCfg, IfLinkState,
};
use dpaa2_api::families::pool_lifecycle::{ObservedPoolObject, RawLabel};
use dpaa2_api::families::{dpci, dpdcei, dpdmai, dprtc};
use dpaa2_api::intent::compiled::Container;
use dpaa2_api::plan::dprc::ObservedContainer;
use dpaa2_hal::families::dpni::{GetAttributes, GetLinkState, SetPrimaryMac};
use dpaa2_hal::families::dprc::{
    Assign, Connect, CreateContainer, CreateDpaiop, CreateDpbp, CreateDpci, CreateDpcon,
    CreateDpdbg, CreateDpdcei, CreateDpdmai, CreateDpdmux, CreateDpio, CreateDpmac, CreateDpmcp,
    CreateDpni, CreateDprtc, CreateDpseci, CreateDpsw, DestroyContainer, DestroyDpaiop,
    DestroyDpbp, DestroyDpci, DestroyDpcon, DestroyDpdbg, DestroyDpdcei, DestroyDpdmai,
    DestroyDpdmux, DestroyDpio, DestroyDpmac, DestroyDpmcp, DestroyDpni, DestroyDprtc,
    DestroyDpseci, DestroyDpsw, Disconnect, GetAttributes as DprcGetAttributes, GetConnection,
    GetObj, GetObjCount, GetPool, GetPoolCount, GetResCount, SetLocked, SetObjLabel, Unassign,
};
use dpaa2_hal::{
    Asserted, AssertionRefusal, Carrier, DpaiopCreate, DpciCreate, DpdbgCreate, DpdceiCreate,
    DpdmaiCreate, DpdmuxCreate, DpdmuxMethod, DpioChannelMode, DpioCreate, DpmacCounter, Dpni,
    DpniAttributes, DpniCreate, Dprc, DprcConnection, DprcObject, DpseciCreate, DpswBroadcast,
    DpswCreate, DpswFlooding, Endpoint, Frame, FslMcSysfs, Handle, Label, McPortal, McStatus,
    ObjectType, ResourceType, ResponseFrame, TransportRefusal, Verb,
};
use dpaa2_trace::{Attempt, Capture, CaptureLog, CaptureSource, Provenance, SharedExporter};

use crate::parse::dpmac_link_type;
use crate::portal::{
    self, ContainerCensus, NamedCarrier, PortalError, listed_as, names, parent_in, send, session,
    settle, walk,
};
use crate::portal_judgment::{
    EBUSY, ENAVAIL, ETIMEDOUT, HeldCapabilities, Refusal, Transport, errno_of,
};
use crate::restool::{
    DPDMUX_COUNTERS, DPMAC_COUNTERS_1039, ceiling_of, classify_dpmac_counters,
    decode_dpdmux_options, decode_dprc_options, decode_dpseci_options, decode_dpsw_connection,
    decode_dpsw_options, default_cores, dpdmux_opt_bit, dpmac_offer, dpni_opt_bit,
    dpni_options_mask, dprc_options_mask, dpseci_options_mask, dpsw_options_mask, map_dpmac_eth_if,
    map_dpni_attributes,
};
use crate::retry::{RetryPolicy, SharedBounds};

/// The api error for a method the portal does not carry yet (mc-portal-backend design D13).
fn not_carried(method: &'static str) -> Error {
    Error::NotCarried { method }
}

/// The api error for a portal failure: a firmware status keeps its raw byte, a guard
/// keeps restool's message, a busy window that never cleared is restool's typed give-up
/// after the `attempts` that ran, and every other refusal is a backend failure.
pub(crate) fn api_error(error: PortalError, attempts: u32) -> Error {
    match error {
        PortalError::Refused(Refusal::Firmware(status)) => Error::McStatus {
            status: status.code(),
        },
        PortalError::Guard(detail) => Error::RestoolGuard {
            detail: detail.to_owned(),
        },
        PortalError::Refused(Refusal::Transport(Transport::Busy)) => Error::PortalBusy {
            attempts,
            detail: TransportRefusal::Busy.to_string(),
        },
        PortalError::Refused(Refusal::Ambiguous {
            firmware,
            transport,
        }) => Error::PortalAmbiguous {
            errno: match transport {
                Transport::Busy => EBUSY,
                Transport::TimedOut => ETIMEDOUT,
                Transport::Kernel(errno) => errno,
            },
            status: firmware.map(McStatus::code),
        },
        other => Error::Backend(format!("portal refusal: {other:?}")),
    }
}

/// The counters `dpmac info` reads, in its print order, each paired with the name
/// [`DPMAC_COUNTERS_1039`] spells (`restool/dpmac_commands.c`:279-307).
const COUNTERS_1039: [DpmacCounter; 28] = [
    DpmacCounter::IngAllFrame,
    DpmacCounter::IngGoodFrame,
    DpmacCounter::IngErrFrame,
    DpmacCounter::IngFrameDiscard,
    DpmacCounter::IngUcastFrame,
    DpmacCounter::IngBcastFrame,
    DpmacCounter::IngMcastFrame,
    DpmacCounter::IngFrame64,
    DpmacCounter::IngFrame127,
    DpmacCounter::IngFrame255,
    DpmacCounter::IngFrame511,
    DpmacCounter::IngFrame1023,
    DpmacCounter::IngFrame1518,
    DpmacCounter::IngFrame1519Max,
    DpmacCounter::IngFrag,
    DpmacCounter::IngJabber,
    DpmacCounter::IngAlignErr,
    DpmacCounter::IngOversized,
    DpmacCounter::IngValidPauseFrame,
    DpmacCounter::IngByte,
    DpmacCounter::EgrGoodFrame,
    DpmacCounter::EgrUcastFrame,
    DpmacCounter::EgrMcastFrame,
    DpmacCounter::EgrBcastFrame,
    DpmacCounter::EgrErrFrame,
    DpmacCounter::EgrUndersized,
    DpmacCounter::EgrValidPauseFrame,
    DpmacCounter::EgrByte,
];

/// The `DPMAC_ETH_IF_*` token of each raw `enum dpmac_eth_if` value
/// (`restool/mc_v9/fsl_dpmac.h`:108-121).
const ETH_IF_TOKENS: [&str; 12] = [
    "DPMAC_ETH_IF_MII",
    "DPMAC_ETH_IF_RMII",
    "DPMAC_ETH_IF_SMII",
    "DPMAC_ETH_IF_GMII",
    "DPMAC_ETH_IF_RGMII",
    "DPMAC_ETH_IF_SGMII",
    "DPMAC_ETH_IF_QSGMII",
    "DPMAC_ETH_IF_XAUI",
    "DPMAC_ETH_IF_XFI",
    "DPMAC_ETH_IF_CAUI",
    "DPMAC_ETH_IF_1000BASEX",
    "DPMAC_ETH_IF_USXGMII",
];

/// The `DPMAC_LINK_TYPE_*` token of each raw `enum dpmac_link_type` value
/// (`restool/mc_v9/fsl_dpmac.h`:86-91).
const LINK_TYPE_TOKENS: [&str; 4] = [
    "DPMAC_LINK_TYPE_NONE",
    "DPMAC_LINK_TYPE_FIXED",
    "DPMAC_LINK_TYPE_PHY",
    "DPMAC_LINK_TYPE_BACKPLANE",
];

/// The token of a raw dpmac enum byte, or a parse error naming the field.
fn token(tokens: &[&'static str], raw: u8, field: &str) -> Result<&'static str, Error> {
    tokens
        .get(usize::from(raw))
        .copied()
        .ok_or_else(|| Error::Parse(format!("dpmac {field} {raw} outside the enum")))
}

/// A per-family actuation plug: the family a create recipe makes and the dprc verb
/// that makes it (mc-portal-backend design D4, D13).
trait FamilyActuator {
    /// The family the recipe makes.
    type Family: dpaa2_hal::Family;
    /// The dprc verb that creates one object and reads back its id.
    type Create: Verb<Family = Dprc, Readback = u32>;
}

/// The shaped create on an open `dprc` session, the frame alone: the label is dprc's own
/// leg, which the dispatch routes (portal-carried-surface design D4).
fn create_shaped<P: FamilyActuator, C: NamedCarrier>(
    dprc: &mut Handle<Dprc>,
    carrier: &mut C,
    caps: HeldCapabilities,
    create: P::Create,
) -> Result<u32, PortalError> {
    send(dprc, carrier, caps, create)
}

/// The dpni plug.
enum DpniActuator {}

impl FamilyActuator for DpniActuator {
    type Family = Dpni;
    type Create = CreateDpni;
}

/// The dpsw plug.
enum DpswActuator {}

impl FamilyActuator for DpswActuator {
    type Family = dpaa2_hal::Dpsw;
    type Create = CreateDpsw;
}

impl DpswActuator {
    /// The create operands for `cfg`.
    fn create(cfg: &DpswCfg) -> Result<CreateDpsw, Error> {
        let max_fdbs = u8::try_from(cfg.max_fdbs()).map_err(|_| {
            Error::Config(format!("dpsw max_fdbs {} exceeds one byte", cfg.max_fdbs()))
        })?;
        Ok(CreateDpsw(DpswCreate {
            num_ifs: cfg.num_ifs(),
            max_fdbs,
            // `enum dpsw_component_type` (`restool/mc_v9/fsl_dpsw.h`:97-100, which mc_v10 includes).
            component_type: match cfg.component_type() {
                ComponentType::CVlan => 0,
                ComponentType::SVlan => 1,
            },
            flooding: match cfg.flooding_cfg() {
                FloodingCfg::PerVlan => DpswFlooding::PerVlan,
                FloodingCfg::PerFdb => DpswFlooding::PerFdb,
            },
            broadcast: match cfg.broadcast_cfg() {
                BroadcastCfg::PerObject => DpswBroadcast::PerObject,
                BroadcastCfg::PerFdb => DpswBroadcast::PerFdb,
            },
            max_vlans: cfg.max_vlans(),
            max_fdb_entries: cfg.max_fdb_entries(),
            fdb_aging_time: cfg.fdb_aging_time(),
            max_fdb_mc_groups: cfg.max_fdb_mc_groups(),
            options: u64::from(dpsw_options_mask(cfg.options())),
        }))
    }
}

/// The dpseci plug.
enum DpseciActuator {}

impl FamilyActuator for DpseciActuator {
    type Family = dpaa2_hal::Dpseci;
    type Create = CreateDpseci;
}

impl DpseciActuator {
    /// The create operands for `cfg`, both queue counts the one `num_queues` as restool sets
    /// them. Priorities fill queues 1 to 8, then queues 9 to 16 in `priorities2`; the options
    /// ride at params byte 16 (`fsl_dpseci_cmd.h`:75-83, bead dpaa2-controlplane-x4h).
    fn create(cfg: &DpseciCfg) -> Result<CreateDpseci, Error> {
        let mut slots = [0u8; 16];
        slots
            .get_mut(..cfg.priorities().len())
            .ok_or_else(|| {
                Error::Config(format!(
                    "dpseci {} priorities exceed sixteen slots",
                    cfg.priorities().len()
                ))
            })?
            .copy_from_slice(cfg.priorities());
        let queues = u8::try_from(cfg.num_queues()).map_err(|_| {
            Error::Config(format!(
                "dpseci num_queues {} exceeds one byte",
                cfg.num_queues()
            ))
        })?;
        Ok(CreateDpseci(DpseciCreate {
            priorities: core::array::from_fn(|at| slots[at]),
            num_tx_queues: queues,
            num_rx_queues: queues,
            options: dpseci_options_mask(cfg.options()),
            priorities2: core::array::from_fn(|at| slots[8 + at]),
        }))
    }
}

/// The dpdmux plug.
enum DpdmuxActuator {}

impl FamilyActuator for DpdmuxActuator {
    type Family = dpaa2_hal::Dpdmux;
    type Create = CreateDpdmux;
}

impl DpdmuxActuator {
    /// The create operands for `cfg`, as restool renders them: `BRIDGE_EN` always set, the
    /// custom key size always dropped (`build_dpdmux_create_args`).
    fn create(cfg: &DpdmuxCfg) -> Result<CreateDpdmux, Error> {
        let default_if = u16::try_from(cfg.default_if).map_err(|_| {
            Error::Config(format!(
                "dpdmux default_if {} exceeds 16 bits",
                cfg.default_if
            ))
        })?;
        let num_ifs = u16::try_from(cfg.num_ifs).map_err(|_| {
            Error::Config(format!("dpdmux num_ifs {} exceeds 16 bits", cfg.num_ifs))
        })?;
        Ok(CreateDpdmux(DpdmuxCreate {
            method: match cfg.method {
                Method::None => DpdmuxMethod::None,
                Method::Mac => DpdmuxMethod::Mac,
                Method::CVlan => DpdmuxMethod::CVlan,
                Method::CVlanMac => DpdmuxMethod::CVlanMac,
                Method::Custom => DpdmuxMethod::Custom,
            },
            num_ifs,
            default_if,
            max_dmat_entries: cfg.max_dmat_entries,
            max_mc_groups: cfg.max_mc_groups,
            options: dpdmux_opt_bit(DpdmuxOpt::BridgeEn),
        }))
    }
}

/// The cited guard whose message is `text`, as the `'static` message the typed refusal
/// carries; `None` for a message no portal guard cites.
pub(crate) fn cited_guard(text: &str) -> Option<&'static str> {
    [DpniActuator::NO_MAC_FILTER]
        .into_iter()
        .find(|cited| *cited == text)
}

impl DpniActuator {
    /// restool's message when the `NO_MAC_FILTER` guard refuses
    /// (`restool/dpni_commands.c`:2039).
    const NO_MAC_FILTER: &'static str =
        "Cannot set MAC address when DPNI_OPT_NO_MAC_FILTER is set!";

    /// The create operands for `cfg`, with `queues` standing in for an unsized block.
    fn create(cfg: &DpniCfg, queues: u8) -> Result<CreateDpni, Error> {
        let narrow = |value: u16, field: &str| {
            u8::try_from(value)
                .map_err(|_| Error::Config(format!("dpni {field} {value} exceeds one byte")))
        };
        let num_queues = match cfg.num_queues.get() {
            0 => queues,
            sized => narrow(sized, "num_queues")?,
        };
        Ok(CreateDpni(DpniCreate {
            options: dpni_options_mask(&cfg.options),
            num_queues,
            num_tcs: narrow(cfg.num_tcs.get(), "num_tcs")?,
            mac_filter_entries: narrow(cfg.mac_filter_entries.get(), "mac_filter_entries")?,
            num_ceetm_ch: narrow(cfg.num_ceetm_ch.get(), "num_ceetm_ch")?,
            vlan_filter_entries: narrow(cfg.vlan_filter_entries.get(), "vlan_filter_entries")?,
            qos_entries: narrow(cfg.qos_entries.get(), "qos_entries")?,
            fs_entries: cfg.fs_entries.get(),
            num_cgs: narrow(cfg.num_cgs.get(), "num_cgs")?,
            num_opr: cfg.num_opr.get(),
            dist_key_size: narrow(cfg.dist_key_size.get(), "dist_key_size")?,
        }))
    }

    /// restool reads the attributes before a MAC update and refuses it under
    /// `DPNI_OPT_NO_MAC_FILTER`, sending no `SET_PRIM_MAC`
    /// (`restool/dpni_commands.c`:2031-2041). restool still exits 0 there; the refusal
    /// here is typed instead, because the MAC is not set.
    fn no_mac_filter_guard(attributes: DpniAttributes) -> Result<(), PortalError> {
        if attributes.options & dpni_opt_bit(DpniOpt::NoMacFilter) != 0 {
            return Err(PortalError::Guard(Self::NO_MAC_FILTER));
        }
        Ok(())
    }
}

/// A carrier that resends a frame the portal refused as busy, within the bounds the
/// restool shim uses (mc-portal-backend design D9, bead dpaa2-controlplane-f59). EBUSY
/// means the MC did not run the command, whether the kernel portal or the MC's own
/// `CMD_STATUS_BUSY` raised it (docs/findings/mc-response-surface.md §4.4), so the
/// resend cannot double-create. A timeout is never resent: the command may have run.
/// It owns the whole budget of a carry, opens included (portal-evidence-hardening D3).
struct Retrying<C: Carrier, P: RetryPolicy = SharedBounds> {
    inner: C,
    policy: P,
    /// The attempts the last busy give-up ran, for its typed refusal to report.
    busy: Arc<AtomicU32>,
}

impl<C: Carrier> Retrying<C> {
    fn new(inner: C) -> Self {
        Self {
            inner,
            policy: SharedBounds,
            busy: Arc::default(),
        }
    }
}

impl<C: Carrier, P: RetryPolicy> Carrier for Retrying<C, P> {
    fn carry(&mut self, frame: Frame) -> Result<ResponseFrame, TransportRefusal> {
        let (outcome, attempts) = self.policy.run(
            || self.inner.carry(frame),
            |outcome| matches!(outcome, Err(TransportRefusal::Busy)),
        );
        if matches!(outcome, Err(TransportRefusal::Busy)) {
            self.busy.store(attempts, Ordering::Relaxed);
        }
        outcome
    }
}

impl<C: NamedCarrier, P: RetryPolicy> NamedCarrier for Retrying<C, P> {
    fn note(&mut self, family: &'static str, verb: &'static str) {
        self.inner.note(family, verb);
    }
}

/// Records every attempt under the names the send seam noted (ADR-0027). It sits
/// below [`Retrying`], so each busy resend journals as its own refused attempt
/// (mc-portal-backend design D18).
struct Teed<C: Carrier> {
    inner: C,
    family: &'static str,
    verb: &'static str,
    log: CaptureLog,
}

impl<C: Carrier> Teed<C> {
    fn new(inner: C, provenance: Provenance) -> Self {
        Self {
            inner,
            family: "",
            verb: "",
            log: CaptureLog::new(provenance),
        }
    }
}

impl<C: Carrier> Carrier for Teed<C> {
    fn carry(&mut self, frame: Frame) -> Result<ResponseFrame, TransportRefusal> {
        let outcome = self.inner.carry(frame);
        match &outcome {
            Ok(response) => {
                self.log
                    .append(frame.bytes(), response.bytes(), self.family, self.verb);
            }
            Err(refusal) => {
                self.log
                    .refuse(frame.bytes(), errno_of(refusal), self.family, self.verb);
            }
        }
        outcome
    }
}

impl<C: Carrier> NamedCarrier for Teed<C> {
    fn note(&mut self, family: &'static str, verb: &'static str) {
        (self.family, self.verb) = (family, verb);
    }
}

/// The portal carrier that opens `/dev/dprc.N` for one command and closes it after. The
/// device admits one opener at a time, so holding it for a whole run fails every concurrent
/// restool open (V-CONC-1, bead dpaa2-controlplane-f59). A busy open reads busy at once, so
/// the outer `Retrying` layer owns the whole budget (portal-evidence-hardening D3).
#[derive(Debug)]
pub struct ReopeningPortal {
    device: String,
    /// Opens the device; a seam so the compound-bound test can count opens
    /// (portal-evidence-hardening D4).
    open: fn(&str) -> std::io::Result<McPortal>,
}

impl Carrier for ReopeningPortal {
    fn carry(&mut self, frame: Frame) -> Result<ResponseFrame, TransportRefusal> {
        let mut portal = (self.open)(&self.device).map_err(open_refusal)?;
        portal.carry(frame)
    }
}

/// The refusal a failed open reads as. EINVAL is the board's collision errno and EBUSY its
/// likely drift (V-CONC-1), matched by the kinds the OS errnos map to; both read busy, and
/// any other error returns verbatim.
fn open_refusal(e: std::io::Error) -> TransportRefusal {
    if e.raw_os_error().is_some()
        && matches!(
            e.kind(),
            std::io::ErrorKind::InvalidInput | std::io::ErrorKind::ResourceBusy
        )
    {
        TransportRefusal::Busy
    } else {
        TransportRefusal::Io(e)
    }
}

/// Opens the root container's `device` once and closes it, as each carried command does
/// ([`ReopeningPortal`]), so a command learns whether the board is reachable before acting.
/// A collision retries within the shared bound (V-CONC-1, portal-evidence-hardening D3).
///
/// # Errors
/// [`Error::PortalBusy`] when the collision outlasts the bound; [`Error::Io`] carrying the
/// system's reason when the device cannot be opened.
pub fn probe_root_device(device: &str) -> Result<(), Error> {
    probe_device(
        device,
        |device| McPortal::open(device).map(drop),
        &SharedBounds,
    )
}

/// [`probe_root_device`] over an `open` seam and a retry `policy`.
fn probe_device(
    device: &str,
    mut open: impl FnMut(&str) -> std::io::Result<()>,
    policy: &impl RetryPolicy,
) -> Result<(), Error> {
    let (outcome, attempts) = policy.run(
        || open(device).map_err(open_refusal),
        |outcome| matches!(outcome, Err(TransportRefusal::Busy)),
    );
    match outcome {
        Ok(()) => Ok(()),
        Err(TransportRefusal::Io(e)) => Err(Error::Io(e)),
        // An open reads only busy or io.
        Err(_) => Err(api_error(
            PortalError::Refused(Refusal::Transport(Transport::Busy)),
            attempts,
        )),
    }
}

/// The one firmware this tool is built for (ADR-0004 §4), as the api reads it.
pub const BUILT_FOR_FIRMWARE: McFirmwareVersion = McFirmwareVersion {
    major: dpaa2_hal::BUILT_FOR_FIRMWARE.major,
    minor: dpaa2_hal::BUILT_FOR_FIRMWARE.minor,
    revision: dpaa2_hal::BUILT_FOR_FIRMWARE.revision,
};

/// The MC backend over one portal carrier, sending frames instead of spawning restool.
pub struct PortalMc<C: Carrier> {
    carrier: RefCell<Retrying<Teed<C>>>,
    /// The carrier's busy give-up count, readable while a method holds the carrier.
    busy: Arc<AtomicU32>,
    caps: HeldCapabilities,
    root: u32,
    bus: FslMcSysfs,
    queues: u8,
    /// The last typed refusal a session ended in, before its api collapse: the wire
    /// leg's evidence (mc-portal-backend design D16).
    refused: Cell<Option<PortalError>>,
    /// Inside one wire step: its sessions accumulate in the capture log until the
    /// caller drains at step end (mc-portal-backend design D10).
    stepping: Cell<bool>,
    /// The firmware version the open's assertion read; a portal built without it has none.
    firmware: Option<McFirmwareVersion>,
}

/// Sends `GET_VERSION` through a carrier from `open` and keeps it only for the built-for
/// firmware (ADR-0004 §4), naming the failing step against `device` on refusal. A busy
/// probe retries within the shared bound (portal-evidence-hardening D3) and gives up as
/// [`Error::PortalBusy`]; a failed open is [`Error::Io`] with the system's reason.
fn assert_firmware<C: Carrier>(
    mut open: impl FnMut() -> C,
    device: &str,
) -> Result<Asserted<C>, Error> {
    let (asserted, attempts) = SharedBounds.run(
        || Asserted::new(open()),
        |outcome| {
            matches!(
                outcome,
                Err((_, AssertionRefusal::Transport(TransportRefusal::Busy)))
            )
        },
    );
    asserted.map_err(|(_, refusal)| match refusal {
        AssertionRefusal::Transport(TransportRefusal::Busy) => api_error(
            PortalError::Refused(Refusal::Transport(Transport::Busy)),
            attempts,
        ),
        AssertionRefusal::Transport(TransportRefusal::Io(e)) => Error::Io(e),
        AssertionRefusal::Transport(other) => {
            Error::Backend(format!("opening {device} failed: {other}"))
        }
        AssertionRefusal::Status(status) => Error::Backend(format!(
            "the firmware assertion on {device} failed: GET_VERSION refused with {status:?}"
        )),
        AssertionRefusal::Mismatch(mismatch) => Error::Backend(format!(
            "the firmware assertion on {device} failed: {mismatch}"
        )),
    })
}

impl PortalMc<Asserted<ReopeningPortal>> {
    /// Opens the portal backend over `/dev/dprc.N` of `root` (mc-portal-backend task 5.5), naming
    /// the failing step on any error. Shared by every CLI that seats the portal. The probe is
    /// the firmware assertion: one `GET_VERSION` per backend seat, before the first carried
    /// command (ADR-0004 §4, mc-portal-backend task 2.4); each command then holds the device
    /// alone ([`ReopeningPortal`]).
    ///
    /// # Errors
    /// [`Error::PortalBusy`] when a collision outlasts the shared bound, [`Error::Io`] when
    /// the device does not open, and otherwise [`Error::Backend`] naming the failing step: the
    /// firmware assertion or the held-capabilities read.
    pub fn open(root: DprcId) -> Result<Self, Error> {
        let container = root.to_string();
        let device = format!("/dev/{container}");
        let carrier = assert_firmware(
            || ReopeningPortal {
                device: device.clone(),
                open: |device| McPortal::open(device),
            },
            &device,
        )?;
        let version = carrier.version();
        let capabilities = HeldCapabilities::read()
            .map_err(|e| Error::Backend(format!("reading the held capabilities failed: {e}")))?;
        let mut portal = Self::new(
            carrier,
            capabilities,
            root.into_inner(),
            FslMcSysfs::new(container),
            Provenance::ObservedLive,
        );
        portal.firmware = Some(McFirmwareVersion {
            major: version.major,
            minor: version.minor,
            revision: version.revision,
        });
        Ok(portal)
    }
}

impl<C: Carrier> PortalMc<C> {
    /// A backend over `carrier` rooted at dprc `root`, holding `caps`, reading driver
    /// binding from `bus`, journaling its frames as `provenance` witnesses. An unsized
    /// dpni create takes one queue per core.
    pub fn new(
        carrier: C,
        caps: HeldCapabilities,
        root: u32,
        bus: FslMcSysfs,
        provenance: Provenance,
    ) -> Self {
        let carrier = Retrying::new(Teed::new(carrier, provenance));
        Self {
            busy: Arc::clone(&carrier.busy),
            carrier: RefCell::new(carrier),
            caps,
            root,
            bus,
            queues: u8::try_from(default_cores()).unwrap_or(u8::MAX),
            refused: Cell::new(None),
            stepping: Cell::new(false),
            firmware: None,
        }
    }

    /// Overrides the unsized-create queue count.
    #[must_use]
    pub fn with_queues(mut self, queues: u8) -> Self {
        self.queues = queues;
        self
    }

    /// Attaches `exporter` to the capture log, so it sees every attempt of the run, the
    /// sessions a later session discards included (ADR-0027).
    #[must_use]
    pub fn with_exporter(self, exporter: SharedExporter) -> Self {
        self.carrier.borrow_mut().inner.log.attach(exporter);
        self
    }

    /// Borrows the carrier, for tests that inspect what was sent.
    ///
    /// # Panics
    /// Panics when a method holds the carrier, which no caller outside a method can see.
    pub fn carrier(&self) -> Ref<'_, C> {
        Ref::map(self.carrier.borrow(), |retrying| &retrying.inner.inner)
    }

    /// Open the dprc session of `container`, run `body`, and close it. Captures left
    /// by earlier traffic are discarded first, so a drain after it holds this session
    /// alone (ADR-0027).
    fn in_dprc<T>(
        &self,
        container: u32,
        body: impl FnOnce(&mut Handle<Dprc>, &mut Retrying<Teed<C>>) -> Result<T, PortalError>,
    ) -> Result<T, Error> {
        let mut carrier = self.carrier.borrow_mut();
        if !self.stepping.get() {
            carrier.inner.log.drain();
        }
        session::<Dprc, _, _>(&mut *carrier, self.caps, container, body).map_err(|e| {
            self.refused.set(Some(e));
            self.refusal(e)
        })
    }

    /// The api error for `error`, a busy give-up reporting the attempts it ran.
    fn refusal(&self, error: PortalError) -> Error {
        api_error(error, self.busy.load(Ordering::Relaxed))
    }

    /// The container listing object `id` of family `F`, from one rows-only walk.
    fn parent_of<F: dpaa2_hal::Family>(&self, id: u32) -> Result<Option<u32>, Error> {
        self.parent_where(id, listed_as::<F>)
    }

    /// The container whose `listed` row is object `id`, from one rows-only walk.
    fn parent_where(
        &self,
        id: u32,
        listed: impl Fn(&DprcObject) -> bool,
    ) -> Result<Option<u32>, Error> {
        let containers: Vec<ContainerCensus> = walk(
            &mut *self.carrier.borrow_mut(),
            self.caps,
            self.root,
            |_, _, _| Ok(()),
        )
        .map_err(|e| self.refusal(e))?;
        Ok(parent_in(&containers, id, listed))
    }
}

impl<C: Carrier> CaptureSource for PortalMc<C> {
    fn drain_captures(&self) -> Vec<Capture> {
        self.carrier.borrow_mut().inner.log.drain()
    }

    fn drain_attempts(&self) -> Vec<Attempt> {
        self.carrier.borrow_mut().inner.log.drain_attempts()
    }
}

/// One frame a declared refusal probe fires through [`PortalMc::fire_probe`]
/// (tier-c-families design D3; ruling R-7.1-1 on bead dpaa2-controlplane-lvt1.16).
/// Closed: each arm is one dpaa2-hal typed sum, so the face sends nothing else.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProbeAct {
    /// `dpaiop.create` on the root's dprc token.
    CreateDpaiop(DpaiopCreate),
    /// `dpaiop.destroy` of this id on the root's dprc token.
    DestroyDpaiop(u32),
    /// `dpaiop.open` of this id, closed again if it opens.
    OpenDpaiop(u32),
    /// `dpaiop.get_api_version` on token 0.
    DpaiopApiVersion,
    /// `dprtc.create` on the root's dprc token.
    CreateDprtc,
}

impl<C: Carrier> PortalMc<C> {
    /// Fires one declared refusal probe; `Ok` renders the answer. The frames stay in
    /// the capture log for [`CaptureSource::drain_captures`], holding this probe alone.
    ///
    /// # Errors
    /// Returns the refusal as the api error.
    pub fn fire_probe(&self, act: ProbeAct) -> Result<String, Error> {
        let caps = self.caps;
        let root = self.root;
        match act {
            ProbeAct::CreateDpaiop(cfg) => self
                .in_dprc(root, |dprc, carrier| {
                    send(dprc, carrier, caps, CreateDpaiop(cfg))
                })
                .map(|id| format!("created dpaiop.{id}")),
            ProbeAct::DestroyDpaiop(id) => self
                .in_dprc(root, |dprc, carrier| {
                    send(dprc, carrier, caps, DestroyDpaiop(id))
                })
                .map(|()| format!("destroyed dpaiop.{id}")),
            ProbeAct::CreateDprtc => self
                .in_dprc(root, |dprc, carrier| send(dprc, carrier, caps, CreateDprtc))
                .map(|id| format!("created dprtc.{id}")),
            ProbeAct::OpenDpaiop(id) => {
                let mut carrier = self.carrier.borrow_mut();
                carrier.inner.log.drain();
                session::<dpaa2_hal::Dpaiop, _, _>(&mut *carrier, caps, id, |_, _| Ok(()))
                    .map(|()| format!("opened dpaiop.{id}"))
                    .map_err(|e| self.refusal(e))
            }
            ProbeAct::DpaiopApiVersion => {
                let mut carrier = self.carrier.borrow_mut();
                carrier.inner.log.drain();
                carrier.note("dpaiop", "get_api_version");
                settle(
                    dpaa2_hal::Dpaiop::api_version(&mut *carrier),
                    dpaa2_hal::Capabilities::NONE,
                    caps,
                )
                .map(|v| format!("api version {}.{}", v.major, v.minor))
                .map_err(|e| self.refusal(e))
            }
        }
    }
}

// ---- wire-primitive leg (mc-portal-backend design D16) ----
//
// Each primitive is one dprc session carrying the hal's typed verbs through the same
// `send` a real actuation uses. Steps the portal has no verb for keep the typed
// not-carried refusal, named per step shape.

/// The hal object type a dprc verb names for `family`; every family has one since the
/// tier-C families joined (tier-c-families design D8).
const fn object_type(family: Family) -> ObjectType {
    match family {
        Family::Dpbp => ObjectType::Dpbp,
        Family::Dpcon => ObjectType::Dpcon,
        Family::Dpdmux => ObjectType::Dpdmux,
        Family::Dpio => ObjectType::Dpio,
        Family::Dpmac => ObjectType::Dpmac,
        Family::Dpmcp => ObjectType::Dpmcp,
        Family::Dpni => ObjectType::Dpni,
        Family::Dprc => ObjectType::Dprc,
        Family::Dpseci => ObjectType::Dpseci,
        Family::Dpsw => ObjectType::Dpsw,
        Family::Dpaiop => ObjectType::Dpaiop,
        Family::Dpci => ObjectType::Dpci,
        Family::Dpdcei => ObjectType::Dpdcei,
        Family::Dpdmai => ObjectType::Dpdmai,
        Family::Dprtc => ObjectType::Dprtc,
        Family::Dpdbg => ObjectType::Dpdbg,
    }
}

/// The hal endpoint of a wire endpoint; the bare object is interface 0.
fn hal_endpoint(endpoint: dpaa2_api::core::model::Endpoint) -> Option<Endpoint> {
    Some(Endpoint {
        object: object_type(endpoint.object().family()),
        id: endpoint.object().ordinal(),
        interface: u16::try_from(endpoint.interface().unwrap_or(0)).ok()?,
    })
}

/// A dpni as the object a dprc verb names.
fn dpni_ref(dpni: DpniId) -> ObjectRef {
    ObjectRef::new(Family::Dpni, dpni.into_inner())
}

/// A switch or demux port's connect: `object.ifx` to the bare `peer` (ADR-0022).
fn port_connect(ancestor: DprcId, object: ObjectRef, ifx: u32, peer: ObjectRef) -> Primitive {
    Primitive::Connect {
        ancestor,
        a: dpaa2_api::core::model::Endpoint::new(object, Some(ifx)),
        b: dpaa2_api::core::model::Endpoint::new(peer, None),
    }
}

/// restool refuses to destroy, re-plug, or move an object a driver holds
/// (`in_use` at `restool/restool.c`:587-615; `restool/dprc_commands.c`:1534, 1564).
fn in_use_guard(bus: &FslMcSysfs, object: &str, situation: &str) -> Result<(), Error> {
    match bus.device_driver(object)? {
        Some(driver) => Err(Error::RestoolGuard {
            detail: format!(
                "{object} cannot be {situation} because it is bound to driver {driver}"
            ),
        }),
        None => Ok(()),
    }
}

/// One row per family the portal creates and destroys as a dprc child: the hal family
/// that lists it, the create a flag-less suite step sends, and the destroy verb. The
/// create operands are what restool sends for the default table
/// ([`crate::wire::default_create_flags`]) over its zeroed cfg (`memset` in each
/// `restool/<family>_commands.c` create). The verbs differ only in operands, so one
/// table generates the three dispatchers; dprc is no row, its container verbs differ
/// in kind (mc-portal-backend design D16).
macro_rules! child_lifecycle {
    ($( $family:ident: $hal:ty, $create:expr, $destroy:ident; )+) => {
        /// The families [`child_lifecycle`] rows carry.
        const CHILD_FAMILIES: &[Family] = &[$( Family::$family ),+];

        /// The flag-less create of `family` on the open `dprc`, `None` off the table.
        fn create_child<C: NamedCarrier>(
            dprc: &mut Handle<Dprc>,
            carrier: &mut C,
            caps: HeldCapabilities,
            family: Family,
        ) -> Option<Result<u32, PortalError>> {
            match family {
                $( Family::$family => Some(send(dprc, carrier, caps, $create)), )+
                _ => None,
            }
        }

        /// The destroy of `family.id` on its parent's open `dprc`, `None` off the table.
        fn destroy_child<C: NamedCarrier>(
            dprc: &mut Handle<Dprc>,
            carrier: &mut C,
            caps: HeldCapabilities,
            family: Family,
            id: u32,
        ) -> Option<Result<(), PortalError>> {
            match family {
                $( Family::$family => Some(send(dprc, carrier, caps, $destroy(id))), )+
                // The tier-C destroys ride the parent's token too (tier-c-families design D8).
                Family::Dpaiop => Some(send(dprc, carrier, caps, DestroyDpaiop(id))),
                Family::Dpci => Some(send(dprc, carrier, caps, DestroyDpci(id))),
                Family::Dpdcei => Some(send(dprc, carrier, caps, DestroyDpdcei(id))),
                Family::Dpdmai => Some(send(dprc, carrier, caps, DestroyDpdmai(id))),
                Family::Dprtc => Some(send(dprc, carrier, caps, DestroyDprtc(id))),
                Family::Dpdbg => Some(send(dprc, carrier, caps, DestroyDpdbg(id))),
                _ => None,
            }
        }

        impl<C: Carrier> PortalMc<C> {
            /// The container listing `family.id`; every family has an arm.
            fn child_parent(&self, family: Family, id: u32) -> Option<Result<Option<u32>, Error>> {
                match family {
                    $( Family::$family => Some(self.parent_of::<$hal>(id)), )+
                    Family::Dprc => Some(self.parent_of::<Dprc>(id)),
                    // No row: a dpmac destroys but has no flag-less create.
                    Family::Dpmac => Some(self.parent_of::<dpaa2_hal::Dpmac>(id)),
                    // No row: the tier-C creates are shaped only, and dpdbg has no handle
                    // family, so the lookup matches the row's type field to the family.
                    Family::Dpaiop
                    | Family::Dpci
                    | Family::Dpdcei
                    | Family::Dpdmai
                    | Family::Dprtc
                    | Family::Dpdbg => Some(self.parent_where(id, |row| {
                        row.obj_type.split(|&byte| byte == 0).next()
                            == Some(family.as_str().as_bytes())
                    })),
                }
            }
        }
    };
}

child_lifecycle! {
    Dpbp: dpaa2_hal::Dpbp, CreateDpbp, DestroyDpbp;
    Dpmcp: dpaa2_hal::Dpmcp, CreateDpmcp, DestroyDpmcp;
    // `--num-priorities=2`.
    Dpcon: dpaa2_hal::Dpcon, CreateDpcon(2), DestroyDpcon;
    // `--channel-mode=DPIO_LOCAL_CHANNEL --num-priorities=8`.
    Dpio: dpaa2_hal::Dpio, CreateDpio(DpioCreate {
        channel_mode: DpioChannelMode::LocalChannel,
        num_priorities: 8,
    }), DestroyDpio;
    // A bare create: every operand zero.
    Dpni: Dpni, CreateDpni(DpniCreate {
        options: 0,
        num_queues: 0,
        num_tcs: 0,
        mac_filter_entries: 0,
        num_ceetm_ch: 0,
        vlan_filter_entries: 0,
        qos_entries: 0,
        fs_entries: 0,
        num_cgs: 0,
        num_opr: 0,
        dist_key_size: 0,
    }), DestroyDpni;
    // `--num-queues=2 --priorities=2,4`: restool sets both queue counts.
    Dpseci: dpaa2_hal::Dpseci, CreateDpseci(DpseciCreate {
        priorities: [2, 4, 0, 0, 0, 0, 0, 0],
        num_tx_queues: 2,
        num_rx_queues: 2,
        options: 0,
        priorities2: [0; 8],
    }), DestroyDpseci;
    // `--num-ifs=2 --flooding-cfg=DPSW_FLOODING_PER_FDB --broadcast-cfg=DPSW_BROADCAST_PER_FDB`.
    Dpsw: dpaa2_hal::Dpsw, CreateDpsw(DpswCreate {
        num_ifs: 2,
        max_fdbs: 0,
        component_type: 0,
        flooding: DpswFlooding::PerFdb,
        broadcast: DpswBroadcast::PerFdb,
        max_vlans: 0,
        max_fdb_entries: 0,
        fdb_aging_time: 0,
        max_fdb_mc_groups: 0,
        options: 0,
    }), DestroyDpsw;
    // `--num-ifs=1`; restool defaults the method to C_VLAN_MAC.
    Dpdmux: dpaa2_hal::Dpdmux, CreateDpdmux(DpdmuxCreate {
        method: DpdmuxMethod::CVlanMac,
        num_ifs: 1,
        default_if: 0,
        max_dmat_entries: 0,
        max_mc_groups: 0,
        options: 0,
    }), DestroyDpdmux;
}

impl<C: Carrier> PortalMc<C> {
    /// One primitive's outcome, or the not-carried shape name.
    #[allow(clippy::too_many_lines)] // one arm per primitive shape
    fn wire_step(&self, step: &Primitive) -> Result<Applied, Error> {
        let caps = self.caps;
        match step {
            Primitive::Create {
                flags: Some(_),
                shape: Some(_),
                ..
            } => Err(crate::wire::both_flags_and_shape()),
            // A dpmac create states its mac id as restool's one flag; the container rides
            // the step typed (`restool/dpmac_commands.c`:79-110).
            Primitive::Create {
                family: Family::Dpmac,
                container,
                flags: Some(flags),
                shape: None,
            } => {
                let mac_id = match flags.as_slice() {
                    [only] => only
                        .strip_prefix("--mac-id=")
                        .and_then(|id| id.parse::<u32>().ok()),
                    _ => None,
                }
                .ok_or_else(|| crate::wire::dpmac_create_flags(flags.as_slice()))?;
                let id = self.in_dprc(container.into_inner(), |dprc, carrier| {
                    send(dprc, carrier, caps, CreateDpmac(mac_id))
                })?;
                Ok(Applied::Created(ObjectRef::new(Family::Dpmac, id)))
            }
            Primitive::CreateContainer { flags: Some(_), .. }
            | Primitive::Create { flags: Some(_), .. } => {
                Err(not_carried("create with restool create flags"))
            }
            // The typed dpni block keeps `create_dpni`'s refusal of the fields the hal create
            // has no slot for (rulings R2, R5 on bead dpaa2-controlplane-teb.8).
            Primitive::Create {
                family: Family::Dpni,
                container,
                shape: Some(CreateShape::Dpni(cfg)),
                ..
            } => {
                let create = DpniActuator::create(cfg, self.queues)?;
                let id = self.in_dprc(container.into_inner(), |dprc, carrier| {
                    create_shaped::<DpniActuator, _>(dprc, carrier, caps, create)
                })?;
                Ok(Applied::Created(ObjectRef::new(Family::Dpni, id)))
            }
            Primitive::Create {
                family: Family::Dpsw,
                container,
                shape: Some(CreateShape::Dpsw(cfg)),
                ..
            } => {
                let create = DpswActuator::create(cfg)?;
                let id = self.in_dprc(container.into_inner(), |dprc, carrier| {
                    create_shaped::<DpswActuator, _>(dprc, carrier, caps, create)
                })?;
                Ok(Applied::Created(ObjectRef::new(Family::Dpsw, id)))
            }
            Primitive::Create {
                family: Family::Dpdmux,
                container,
                shape: Some(CreateShape::Dpdmux(cfg)),
                ..
            } => {
                let create = DpdmuxActuator::create(cfg)?;
                let id = self.in_dprc(container.into_inner(), |dprc, carrier| {
                    create_shaped::<DpdmuxActuator, _>(dprc, carrier, caps, create)
                })?;
                Ok(Applied::Created(ObjectRef::new(Family::Dpdmux, id)))
            }
            Primitive::Create {
                family: Family::Dpseci,
                container,
                shape: Some(CreateShape::Dpseci(cfg)),
                ..
            } => {
                let create = DpseciActuator::create(cfg)?;
                let id = self.in_dprc(container.into_inner(), |dprc, carrier| {
                    create_shaped::<DpseciActuator, _>(dprc, carrier, caps, create)
                })?;
                Ok(Applied::Created(ObjectRef::new(Family::Dpseci, id)))
            }
            // The pool shapes map onto the hal's per-family creates, dpcon's priority count
            // carried whole (rulings R-3.6-1 and R-3.6-2 on bead dpaa2-controlplane-teb.12).
            Primitive::Create {
                family: Family::Dpbp,
                container,
                shape: Some(CreateShape::Dpbp),
                ..
            } => {
                let id = self.in_dprc(container.into_inner(), |dprc, carrier| {
                    send(dprc, carrier, caps, CreateDpbp)
                })?;
                Ok(Applied::Created(ObjectRef::new(Family::Dpbp, id)))
            }
            Primitive::Create {
                family: Family::Dpmcp,
                container,
                shape: Some(CreateShape::Dpmcp),
                ..
            } => {
                let id = self.in_dprc(container.into_inner(), |dprc, carrier| {
                    send(dprc, carrier, caps, CreateDpmcp)
                })?;
                Ok(Applied::Created(ObjectRef::new(Family::Dpmcp, id)))
            }
            Primitive::Create {
                family: Family::Dpcon,
                container,
                shape: Some(CreateShape::Dpcon(priorities)),
                ..
            } => {
                let id = self.in_dprc(container.into_inner(), |dprc, carrier| {
                    send(dprc, carrier, caps, CreateDpcon(priorities.get()))
                })?;
                Ok(Applied::Created(ObjectRef::new(Family::Dpcon, id)))
            }
            Primitive::Create {
                family: Family::Dpio,
                container,
                shape: Some(CreateShape::Dpio(cfg)),
                ..
            } => {
                let create = CreateDpio(DpioCreate {
                    channel_mode: match cfg.mode {
                        ChannelMode::LocalChannel => DpioChannelMode::LocalChannel,
                        ChannelMode::NoChannel => DpioChannelMode::NoChannel,
                    },
                    num_priorities: cfg.priorities.get(),
                });
                let id = self.in_dprc(container.into_inner(), |dprc, carrier| {
                    send(dprc, carrier, caps, create)
                })?;
                Ok(Applied::Created(ObjectRef::new(Family::Dpio, id)))
            }
            // The tier-C shapes follow the pool pattern: one create on the dprc token, no
            // post-create programming (tier-c-families design D8). The typed shapes zero-fill
            // the options words restool's client leaves uninitialized (DPCI-I2).
            Primitive::Create {
                family: Family::Dpci,
                container,
                shape: Some(CreateShape::Dpci(priorities)),
                ..
            } => {
                let create = CreateDpci(DpciCreate {
                    num_of_priorities: priorities.get(),
                    options: 0,
                });
                let id = self.in_dprc(container.into_inner(), |dprc, carrier| {
                    send(dprc, carrier, caps, create)
                })?;
                Ok(Applied::Created(ObjectRef::new(Family::Dpci, id)))
            }
            Primitive::Create {
                family: Family::Dpdcei,
                container,
                shape: Some(CreateShape::Dpdcei(cfg)),
                ..
            } => {
                // `enum dpdcei_engine`, the inverse of the attribute read's decode.
                let engine = match cfg.engine {
                    dpdcei::Engine::Compression => 0,
                    dpdcei::Engine::Decompression => 1,
                };
                let create = CreateDpdcei(DpdceiCreate {
                    engine,
                    priority: cfg.priority.get(),
                });
                let id = self.in_dprc(container.into_inner(), |dprc, carrier| {
                    send(dprc, carrier, caps, create)
                })?;
                Ok(Applied::Created(ObjectRef::new(Family::Dpdcei, id)))
            }
            Primitive::Create {
                family: Family::Dpdmai,
                container,
                shape: Some(CreateShape::Dpdmai(cfg)),
                ..
            } => {
                let create = CreateDpdmai(DpdmaiCreate {
                    num_queues: cfg.num_queues.get(),
                    priorities: cfg.priorities.map(dpdmai::Priority::get),
                    options: 0,
                });
                let id = self.in_dprc(container.into_inner(), |dprc, carrier| {
                    send(dprc, carrier, caps, create)
                })?;
                Ok(Applied::Created(ObjectRef::new(Family::Dpdmai, id)))
            }
            Primitive::Create {
                family: Family::Dprtc,
                container,
                shape: Some(CreateShape::Dprtc),
                ..
            } => {
                let id = self.in_dprc(container.into_inner(), |dprc, carrier| {
                    send(dprc, carrier, caps, CreateDprtc)
                })?;
                Ok(Applied::Created(ObjectRef::new(Family::Dprtc, id)))
            }
            // Root-pinned as `cmd_dpdbg_create` sends it: the root's token, id 0, and the
            // root as its container, whatever container the step names
            // (`restool/dpdbg_commands.c`:724-730).
            Primitive::Create {
                family: Family::Dpdbg,
                shape: Some(CreateShape::Dpdbg),
                ..
            } => {
                let create = CreateDpdbg(DpdbgCreate {
                    dpdbg_id: 0,
                    dpdbg_container_id: self.root,
                });
                let id =
                    self.in_dprc(self.root, |dprc, carrier| send(dprc, carrier, caps, create))?;
                Ok(Applied::Created(ObjectRef::new(Family::Dpdbg, id)))
            }
            Primitive::Create {
                family,
                shape: Some(_),
                ..
            } => Err(crate::wire::foreign_shape(*family)),
            Primitive::Create {
                family,
                container,
                flags: None,
                shape: None,
            } if CHILD_FAMILIES.contains(family) => {
                let id = self.in_dprc(container.into_inner(), |dprc, carrier| {
                    create_child(dprc, carrier, caps, *family).transpose()
                })?;
                let id = id.ok_or_else(|| not_carried("wire create"))?;
                Ok(Applied::Created(ObjectRef::new(*family, id)))
            }
            Primitive::Destroy { object } => self.wire_destroy(*object).map(|()| Applied::Done),
            Primitive::SetMac { dpni, mac } => {
                McControl::set_mac(self, *dpni, *mac).map(|()| Applied::Done)
            }
            Primitive::SetPlugged {
                container,
                object,
                plugged,
            } => {
                let ty = object_type(object.family());
                in_use_guard(&self.bus, &object.to_string(), "changed plugged state")?;
                let target = container.into_inner();
                self.in_dprc(target, |dprc, carrier| {
                    send(
                        dprc,
                        carrier,
                        caps,
                        Assign(target, ty, object.ordinal(), *plugged),
                    )
                })
                .map(|()| Applied::Done)
            }
            Primitive::Assign {
                parent,
                object,
                child,
            } => {
                let ty = object_type(object.family());
                self.move_guard(*parent, *object)?;
                self.in_dprc(parent.into_inner(), |dprc, carrier| {
                    send(
                        dprc,
                        carrier,
                        caps,
                        Assign(child.into_inner(), ty, object.ordinal(), false),
                    )
                })
                .map(|()| Applied::Done)
            }
            Primitive::Unassign {
                parent,
                object,
                child,
            } => {
                let ty = object_type(object.family());
                self.move_guard(*child, *object)?;
                self.in_dprc(parent.into_inner(), |dprc, carrier| {
                    send(
                        dprc,
                        carrier,
                        caps,
                        Unassign(child.into_inner(), ty, object.ordinal()),
                    )
                })
                .map(|()| Applied::Done)
            }
            Primitive::SetLabel {
                container,
                object,
                label,
            } => self.wire_set_label(*container, *object, label),
            Primitive::Connect { ancestor, a, b } => {
                let (Some(a), Some(b)) = (hal_endpoint(*a), hal_endpoint(*b)) else {
                    return Err(not_carried("wire connect"));
                };
                self.in_dprc(ancestor.into_inner(), |dprc, carrier| {
                    send(dprc, carrier, caps, Connect(a, b))
                })
                .map(|()| Applied::Done)
            }
            Primitive::Disconnect { ancestor, endpoint } => {
                let endpoint =
                    hal_endpoint(*endpoint).ok_or_else(|| not_carried("wire disconnect"))?;
                self.in_dprc(ancestor.into_inner(), |dprc, carrier| {
                    send(dprc, carrier, caps, Disconnect(endpoint))
                })
                .map(|()| Applied::Done)
            }
            // restool's flag-less `dprc create` sends its default options and no label.
            Primitive::CreateContainer {
                parent,
                flags: None,
            } => {
                let mask = dprc_options_mask(dprc::Options::DEFAULT);
                let id = self.in_dprc(parent.into_inner(), |dprc, carrier| {
                    send(dprc, carrier, caps, CreateContainer(mask, None))
                })?;
                Ok(Applied::Created(ObjectRef::new(Family::Dprc, id)))
            }
            Primitive::SetLocked { container, locked } => {
                McControl::dprc_set_locked(self, *container, *locked).map(|()| Applied::Done)
            }
            // The other families have no create verb.
            Primitive::Create { .. } => Err(not_carried("wire create")),
            // The rescan is a bus write, never an MC command (ruling R-3.7-2).
            Primitive::Rescan => self.bus.rescan().map(|()| Applied::Done).map_err(Error::Io),
        }
    }

    /// The label stamp on the holding container's handle; an oversize label refuses before
    /// any frame, as in `create_dpni`.
    fn wire_set_label(
        &self,
        container: DprcId,
        object: ObjectRef,
        label: &ConstructName,
    ) -> Result<Applied, Error> {
        let ty = object_type(object.family());
        let label = label
            .as_str()
            .parse::<Label>()
            .map_err(|refusal| Error::Config(format!("label `{label}`: {refusal}")))?;
        let caps = self.caps;
        self.in_dprc(container.into_inner(), |dprc, carrier| {
            send(
                dprc,
                carrier,
                caps,
                SetObjLabel(ty, object.ordinal(), label),
            )
        })
        .map(|()| Applied::Done)
    }

    /// restool's destroy order: the driver guard, the existence check, then the verb on
    /// the parent (`restool/dpni_commands.c`:1955-1975, `find_obj` at `restool/restool.c`:473).
    fn wire_destroy(&self, object: ObjectRef) -> Result<(), Error> {
        let family = object.family();
        in_use_guard(&self.bus, &object.to_string(), "destroyed")?;
        let Some(parent) = self.child_parent(family, object.ordinal()) else {
            return Err(not_carried("wire destroy"));
        };
        let Some(parent) = parent? else {
            return Err(Error::RestoolGuard {
                detail: format!("{object} does not exist"),
            });
        };
        let (caps, id) = (self.caps, object.ordinal());
        self.in_dprc(parent, |dprc, carrier| {
            if family == Family::Dprc {
                return send(dprc, carrier, caps, DestroyContainer(id)).map(Some);
            }
            if family == Family::Dpmac {
                return send(dprc, carrier, caps, DestroyDpmac(id)).map(Some);
            }
            destroy_child(dprc, carrier, caps, family, id).transpose()
        })?
        .ok_or_else(|| not_carried("wire destroy"))
    }
}

// ---- wire-read leg (portal-carried-surface design D4) ----
//
// Each probe is one family's reads, decoded as restool prints and parses them, so the
// dispatch's composed observe equals restool's own assembly field for field.

impl<C: Carrier> PortalMc<C> {
    /// One verb in its own session on `object`'s handle, the read each tier-C probe takes
    /// (tier-c-families design D8).
    fn read_one<V: Verb>(&self, object: ObjectRef, verb: V) -> Result<V::Readback, Error> {
        let caps = self.caps;
        session::<V::Family, _, _>(
            &mut *self.carrier.borrow_mut(),
            caps,
            object.ordinal(),
            |handle, carrier| send(handle, carrier, caps, verb),
        )
        .map_err(|e| self.refusal(e))
    }

    /// The dpdmux attribute half: `GET_ATTR` V2, so the V3 table sizes and the V4 custom key
    /// size stay `None`, as restool prints none of them at the pinned version. A method or
    /// manipulation restool's printer asserts on reads `None`.
    fn read_dpdmux_attributes(&self, dpdmux: ObjectRef) -> Result<DpdmuxDetail, Error> {
        let caps = self.caps;
        let a = session::<dpaa2_hal::Dpdmux, _, _>(
            &mut *self.carrier.borrow_mut(),
            caps,
            dpdmux.ordinal(),
            |handle, carrier| {
                send(
                    handle,
                    carrier,
                    caps,
                    dpaa2_hal::families::dpdmux::GetAttributes,
                )
            },
        )
        .map_err(|e| self.refusal(e))?;
        // `print_dpdmux_method` and `print_dpdmux_manip` (`restool/dpdmux_commands.c`:400-433).
        let method = match a.method {
            0 => Some(Method::None),
            1 => Some(Method::CVlanMac),
            2 => Some(Method::Mac),
            3 => Some(Method::CVlan),
            5 => Some(Method::Custom),
            _ => None,
        };
        Ok(DpdmuxDetail {
            id: Some(a.id),
            plugged: None,
            options: Some(decode_dpdmux_options(a.options)),
            method,
            manip: (a.manip == 0).then(|| "DPDMUX_MANIP_NONE".to_owned()),
            num_ifs: Some(u32::from(a.num_ifs)),
            default_if: Some(u32::from(a.default_if)),
            mem_size: Some(a.mem_size),
            max_dmat_entries: None,
            max_mc_groups: None,
            max_vlan_ids: None,
            custom_key_size: None,
            ifaces: BTreeMap::new(),
        })
    }

    /// The dprc facts: the plugged bit from the object's row in one walk, then each
    /// interface's far end on the root's handle, as `print_dpdmux_endpoint` reads them
    /// (`restool/dpdmux_commands.c`:316-366). A refused lookup prints no connection line in
    /// restool, so it reads unobservable.
    fn read_dprc_facts(&self, object: ObjectRef, interfaces: u32) -> Result<Readback, Error> {
        let ty = object_type(object.family());
        let caps = self.caps;
        let containers = walk(
            &mut *self.carrier.borrow_mut(),
            caps,
            self.root,
            |_, _, _| Ok(()),
        )
        .map_err(|e| self.refusal(e))?;
        let row = containers.iter().flat_map(|c| &c.objects).find(|row| {
            row.id == object.ordinal() && name_of(&row.obj_type) == object.family().as_str()
        });
        let Some(row) = row else {
            // `find_obj` (`restool/restool.c`:473).
            return Err(Error::RestoolGuard {
                detail: format!("{object} does not exist"),
            });
        };
        // DPRC_OBJ_STATE_PLUGGED (`restool/mc_v10/fsl_dprc.h`:241).
        let plugged = Some(row.state & 0x2 != 0);
        let ports = self.in_dprc(self.root, |dprc, carrier| {
            let mut ports = BTreeMap::new();
            for k in 0..interfaces {
                let interface = u16::try_from(k).unwrap_or(u16::MAX);
                let end = Endpoint {
                    object: ty,
                    id: object.ordinal(),
                    interface,
                };
                let face = match send(dprc, carrier, caps, GetConnection(end)) {
                    Ok(link) => port_face(&link),
                    Err(PortalError::Refused(Refusal::Firmware(_))) => PortFace {
                        face: DpswIfFace::Unobservable,
                        link: None,
                    },
                    Err(other) => return Err(other),
                };
                ports.insert(k, face);
            }
            Ok(ports)
        })?;
        Ok(Readback::DprcFacts { plugged, ports })
    }

    /// Each interface's own readout on the dpdmux's handle. A refused counter reads unread
    /// where restool prints the previous counter's value again (display-only).
    fn read_dpdmux_ports(
        &self,
        dpdmux: ObjectRef,
        interfaces: u32,
        skip_uplink: bool,
    ) -> Result<Readback, Error> {
        use dpaa2_hal::families::dpdmux::{DpdmuxCounter, GetMaxFrameLength, IfGetCounter};
        let unread = || {
            CounterReadout::new(
                DPDMUX_COUNTERS
                    .iter()
                    .map(|name| ((*name).to_owned(), DpswCounterRead::Unread))
                    .collect(),
            )
        };
        let caps = self.caps;
        session::<dpaa2_hal::Dpdmux, _, _>(
            &mut *self.carrier.borrow_mut(),
            caps,
            dpdmux.ordinal(),
            |handle, carrier| {
                let mut ports = BTreeMap::new();
                for k in 0..interfaces {
                    if k == 0 && skip_uplink {
                        let readout = PortReadout {
                            max_frame_length: None,
                            counters: unread(),
                        };
                        ports.insert(k, readout);
                        continue;
                    }
                    let interface = u16::try_from(k).unwrap_or(u16::MAX);
                    let length = send(handle, carrier, caps, GetMaxFrameLength(interface))?;
                    let counters = DPDMUX_COUNTERS
                        .iter()
                        .zip(DpdmuxCounter::ALL)
                        .map(|(name, counter)| {
                            let read =
                                send(handle, carrier, caps, IfGetCounter(interface, counter))
                                    .map_or(DpswCounterRead::Unread, DpswCounterRead::Known);
                            ((*name).to_owned(), read)
                        })
                        .collect();
                    let readout = PortReadout {
                        max_frame_length: Some(u32::from(length)),
                        counters: CounterReadout::new(counters),
                    };
                    ports.insert(k, readout);
                }
                Ok(ports)
            },
        )
        .map(Readback::DpdmuxPorts)
        .map_err(|e| self.refusal(e))
    }
}

/// The text of a NUL-padded name field.
fn name_of(field: &[u8; 16]) -> &str {
    let end = field.iter().position(|&b| b == 0).unwrap_or(field.len());
    std::str::from_utf8(&field[..end]).unwrap_or("")
}

/// One interface's far end as restool prints it and parses it back: no connection is
/// `none`, a switch or demux peer prints with its interface (which the parse cannot name),
/// another peer prints only on interface 0, and the link reads up, down, or n/a
/// (`restool/dpdmux_commands.c`:342-366).
fn port_face(link: &dpaa2_hal::families::dprc::DprcConnection) -> PortFace {
    if link.state == -1 {
        return PortFace {
            face: DpswIfFace::Disconnected,
            link: Some(IfLinkState::NotApplicable),
        };
    }
    let peer = name_of(&link.ep2_type);
    let face = if peer == "dpsw" || peer == "dpdmux" {
        decode_dpsw_connection(&format!("{peer}.{}.{}", link.ep2_id, link.ep2_interface_id))
    } else if link.ep2_interface_id == 0 {
        decode_dpsw_connection(&format!("{peer}.{}", link.ep2_id))
    } else {
        DpswIfFace::Unobservable
    };
    let link = match link.state {
        1 => Some(IfLinkState::Up),
        0 => Some(IfLinkState::Down),
        _ => None,
    };
    PortFace { face, link }
}

// ---- dprc reads (portal-carried-surface task 3.7) ----
//
// The dprc reads ride backend-local (portal-carried-surface design D4, the dprc-owned
// refinement of ruling R-3.7-3), each read back as restool prints and parses it so both
// backends assemble the same observation.

/// The core family a row's type field names; a row of any other type is skipped, as
/// `parse_dprc_rows` skips it.
fn family_of(field: &[u8; 16]) -> Option<Family> {
    let name = name_of(field);
    ALL_FAMILIES
        .iter()
        .copied()
        .find(|family| family.as_str() == name)
}

/// `DPRC_OBJ_STATE_PLUGGED` (`restool/mc_v10/fsl_dprc.h`:241).
fn plugged(row: &DprcObject) -> bool {
    row.state & 0x2 != 0
}

/// The `endpoint:` line restool prints for a link: a switch or demux peer with its
/// interface, another peer only on interface 0, and no line otherwise
/// (`print_dpni_endpoint`, `restool/dpni_commands.c`:646-657; `print_dpmac_endpoint` alike).
fn endpoint_line(link: &DprcConnection) -> String {
    if link.state == -1 {
        return "endpoint: No object associated".to_owned();
    }
    let peer = name_of(&link.ep2_type);
    if peer == "dpsw" || peer == "dpdmux" {
        format!("endpoint: {peer}.{}.{}", link.ep2_id, link.ep2_interface_id)
    } else if link.ep2_interface_id == 0 {
        format!("endpoint: {peer}.{}", link.ep2_id)
    } else {
        String::new()
    }
}

/// One container's object rows on its open dprc session, as `dprc show` lists them.
fn rows_on<C: NamedCarrier>(
    dprc: &mut Handle<Dprc>,
    carrier: &mut C,
    caps: HeldCapabilities,
) -> Result<Vec<DprcObject>, PortalError> {
    let count = send(dprc, carrier, caps, GetObjCount)?;
    (0..count)
        .map(|index| send(dprc, carrier, caps, GetObj(index)))
        .collect()
}

impl<C: Carrier> PortalMc<C> {
    /// One container's object rows in one dprc session.
    fn rows(&self, container: u32) -> Result<Vec<DprcObject>, Error> {
        let caps = self.caps;
        self.in_dprc(container, |dprc, carrier| rows_on(dprc, carrier, caps))
    }

    /// A root child as restool's `observe_child` reads it: the options and residents from
    /// the child's own session, the label from its root row.
    fn child(&self, row: &DprcObject) -> Result<ObservedContainer, Error> {
        let caps = self.caps;
        let (attributes, rows) = self.in_dprc(row.id, |dprc, carrier| {
            let attributes = send(dprc, carrier, caps, DprcGetAttributes)?;
            Ok((attributes, rows_on(dprc, carrier, caps)?))
        })?;
        // A grandchild container is no resident, and origin is unobservable.
        let residents: BTreeMap<ObjectRef, ObservedResident> = rows
            .iter()
            .filter_map(|r| {
                let family = family_of(&r.obj_type).filter(|f| *f != Family::Dprc)?;
                let resident = ObservedResident {
                    origin: None,
                    plugged: plugged(r),
                };
                Some((ObjectRef::new(family, r.id), resident))
            })
            .collect();
        Ok(ObservedContainer {
            state: ContainerState::classify(&residents),
            options: decode_dprc_options(attributes.options),
            label: label_of(&row.label).unwrap_or_else(ConstructName::empty),
            placement: Container::Root,
            residents,
        })
    }

    /// The MC-level pools `dprc show mc.global --resources` lists: dprc.0's pools, each with
    /// its count (`show_mc_resources`, `restool/dprc_commands.c`:681-731).
    fn mc_pools(&self) -> Result<BTreeMap<String, i64>, Error> {
        let caps = self.caps;
        self.in_dprc(0, |dprc, carrier| {
            let count = send(dprc, carrier, caps, GetPoolCount)?;
            let mut pools = BTreeMap::new();
            for index in 0..count {
                let field = send(dprc, carrier, caps, GetPool(index))?;
                let name = name_of(&field).to_owned();
                // A name the operand cannot carry has no count to read.
                let Ok(ty) = name.parse::<ResourceType>() else {
                    continue;
                };
                let n = send(dprc, carrier, caps, GetResCount(ty))?;
                pools.insert(name, i64::from(n));
            }
            Ok(pools)
        })
    }
}

// ---- dprc actuations (portal-carried-surface task 3.7) ----
//
// Each dprc actuation is one hal verb in its container's session, carried backend-local
// (portal-carried-surface design D4). An intent verb that has a wire primitive runs that
// primitive's arm, so the two ports share one encode path (bead dpaa2-controlplane-t4s).

impl<C: Carrier> PortalMc<C> {
    /// One wire step run for an intent verb, its outcome dropped.
    fn step(&self, step: &Primitive) -> Result<(), Error> {
        self.wire_step(step).map(|_| ())
    }

    /// The container listing `object` of hal family `F`, or restool's `find_obj` refusal
    /// (`restool/restool.c`:473).
    fn parent_or_guard<F: dpaa2_hal::Family>(&self, object: ObjectRef) -> Result<DprcId, Error> {
        self.parent_of::<F>(object.ordinal())?
            .map(DprcId::new)
            .ok_or_else(|| Error::RestoolGuard {
                detail: format!("{object} does not exist"),
            })
    }

    /// restool's move guards, before any frame: a driver-bound object, then one `container`
    /// lists plugged (`restool/dprc_commands.c`:1555-1587).
    fn move_guard(&self, container: DprcId, object: ObjectRef) -> Result<(), Error> {
        in_use_guard(&self.bus, &object.to_string(), "moved")?;
        let held = self.rows(container.into_inner())?.iter().any(|row| {
            family_of(&row.obj_type) == Some(object.family())
                && row.id == object.ordinal()
                && plugged(row)
        });
        if held {
            return Err(Error::RestoolGuard {
                detail: format!(
                    "{object} cannot be moved because it is currently in plugged state; \
                     unplug it first"
                ),
            });
        }
        Ok(())
    }
}

impl<C: Carrier> WireRead for PortalMc<C> {
    fn read(&self, probe: &Probe) -> Result<Readback, Error> {
        match probe {
            Probe::DpdmuxAttributes { dpdmux } => self
                .read_dpdmux_attributes(*dpdmux)
                .map(Readback::DpdmuxAttributes),
            Probe::DprcFacts { object, interfaces } => self.read_dprc_facts(*object, *interfaces),
            Probe::DpdmuxPorts {
                dpdmux,
                interfaces,
                skip_uplink,
            } => self.read_dpdmux_ports(*dpdmux, *interfaces, *skip_uplink),
            Probe::DpciAttributes { dpci } => {
                let a = self.read_one(*dpci, dpaa2_hal::families::dpci::GetAttributes)?;
                Ok(Readback::DpciAttributes(dpci::DpciAttributes {
                    id: Some(a.id),
                    num_priorities: Some(a.num_of_priorities),
                }))
            }
            Probe::DpciPeer { dpci } => {
                let p = self.read_one(*dpci, dpaa2_hal::families::dpci::GetPeerAttributes)?;
                // restool reads the le32 id as an int and prints `no peer` for -1
                // (`restool/dpci_commands.c`:335-342).
                Ok(Readback::DpciPeer(Some(if p.peer_id == u32::MAX {
                    dpci::DpciPeer::NoPeer
                } else {
                    dpci::DpciPeer::Connected {
                        id: p.peer_id,
                        num_priorities: Some(p.num_of_priorities),
                    }
                })))
            }
            Probe::DpciLinkState { dpci } => self
                .read_one(*dpci, dpaa2_hal::families::dpci::GetLinkState)
                .map(|up| Readback::DpciLinkState(Some(up))),
            Probe::DpdceiAttributes { dpdcei } => {
                let a = self.read_one(*dpdcei, dpaa2_hal::families::dpdcei::GetAttributes)?;
                // `print_dpdcei_engine` (`restool/dpdcei_commands.c`:164-178) asserts on any
                // other raw, so it reads `None`.
                let engine = match a.engine {
                    0 => Some(dpdcei::Engine::Compression),
                    1 => Some(dpdcei::Engine::Decompression),
                    _ => None,
                };
                Ok(Readback::DpdceiAttributes(dpdcei::DpdceiAttributes {
                    id: Some(a.id),
                    engine,
                }))
            }
            Probe::DpdmaiAttributes { dpdmai } => {
                let a = self.read_one(*dpdmai, dpaa2_hal::families::dpdmai::GetAttributes)?;
                Ok(Readback::DpdmaiAttributes(dpdmai::DpdmaiAttributes {
                    id: Some(a.id),
                    num_priorities: Some(a.num_of_priorities),
                    num_queues: Some(a.num_of_queues),
                    options: Some(a.options),
                }))
            }
            // One session, as `dprtc info` reads it: open, get_attr, the token-0
            // get_api_version, close (ruling R-7.1-4 on bead dpaa2-controlplane-lvt1.16).
            Probe::DprtcAttributes { dprtc } => {
                let caps = self.caps;
                let (attr, version) = session::<dpaa2_hal::Dprtc, _, _>(
                    &mut *self.carrier.borrow_mut(),
                    caps,
                    dprtc.ordinal(),
                    |handle, carrier| {
                        let attr = send(
                            handle,
                            carrier,
                            caps,
                            dpaa2_hal::families::dprtc::GetAttributes,
                        )?;
                        carrier.note("dprtc", "get_api_version");
                        let version = settle(
                            dpaa2_hal::Dprtc::api_version(carrier),
                            dpaa2_hal::Capabilities::NONE,
                            caps,
                        )?;
                        Ok((attr, version))
                    },
                )
                .map_err(|e| self.refusal(e))?;
                Ok(Readback::DprtcAttributes(dprtc::DprtcAttributes {
                    id: Some(attr.id),
                    version: Some((version.major, version.minor)),
                }))
            }
        }
    }
}

impl<C: Carrier> WireControl for PortalMc<C> {
    fn actuate(&self, step: &Primitive) -> Actuated {
        // Frames ride the capture log (ADR-0027); a refusal leaves its neutral facts as
        // evidence, a guard the api error alone carries included (mc-portal-backend design D16).
        // A step's captures are every session it opens; the stale log goes first.
        self.carrier.borrow_mut().inner.log.drain();
        self.refused.set(None);
        self.stepping.set(true);
        let result = self.wire_step(step);
        self.stepping.set(false);
        let facts = match (&result, self.refused.take()) {
            (Err(_), Some(typed)) => Some(crate::equivalence::facts(typed)),
            (Err(Error::RestoolGuard { detail }), None) => Some(PortalRefusal {
                errno: None,
                status: None,
                capability_held: None,
                guard: Some(detail.clone()),
            }),
            _ => None,
        };
        Actuated {
            outcome: crate::wire::nest(result),
            evidence: facts.map(Evidence::Portal).into_iter().collect(),
        }
    }
}

impl<C: Carrier> McControl for PortalMc<C> {
    fn root(&self) -> DprcId {
        DprcId::new(self.root)
    }

    fn observe(&self) -> Result<ObservedTopology, Error> {
        let census = portal::observe(&mut *self.carrier.borrow_mut(), self.caps, self.root)
            .map_err(|e| self.refusal(e))?;
        // The root container's rows only, as `dprc show <root>` lists them.
        let rows = census
            .containers
            .first()
            .map_or(&[][..], |root| &root.objects[..]);
        let detail = |id: u32| {
            census
                .dpnis
                .iter()
                .find(|dpni| dpni.id == id)
                .map(|dpni| dpni.detail)
        };
        let dpnis = rows
            .iter()
            .filter(|row| names::<Dpni>(&row.obj_type))
            .map(|row| ObservedDpni {
                id: DpniId::new(row.id),
                label: label_of(&row.label),
                connected_to: census
                    .dpmacs
                    .iter()
                    .find(|dpmac| {
                        dpmac.links.iter().any(|link| {
                            link.state != -1
                                && link.ep2_id == row.id
                                && names::<Dpni>(&link.ep2_type)
                        })
                    })
                    .map(|dpmac| DpmacId::new(dpmac.id)),
                mac: detail(row.id).map(|dpni| MacAddr::new(dpni.mac)),
                // netdev is a kernel concern, as on the restool path (`restool.rs` observe).
                netdev: None,
                attributes: BTreeMap::new(),
                cfg_observation: detail(row.id)
                    .and_then(|dpni| map_dpni_attributes(&dpni.attributes)),
            })
            .collect();
        let dpmacs = census
            .dpmacs
            .iter()
            .filter(|dpmac| {
                rows.iter()
                    .any(|row| row.id == dpmac.id && names::<dpaa2_hal::Dpmac>(&row.obj_type))
            })
            .map(|dpmac| {
                let raw = dpmac.detail.attributes.link_type;
                let link_type = dpmac_link_type(token(&LINK_TYPE_TOKENS, raw, "link type")?)
                    .ok_or_else(|| Error::Parse(format!("dpmac link type {raw}")))?
                    .topo;
                Ok(ObservedDpmac {
                    id: DpmacId::new(dpmac.id),
                    link_type,
                    mac: Some(MacAddr::new(dpmac.detail.mac)),
                })
            })
            .collect::<Result<_, Error>>()?;
        Ok(ObservedTopology { dpnis, dpmacs })
    }

    // The census walk and its dpmac reads, then the MC-level pools (ruling R-3.7-3, option
    // A). Each offer reads back through restool's `dpmac info` print and parse.
    fn read_inventory(&self) -> Result<Inventory, Error> {
        let census = portal::observe(&mut *self.carrier.borrow_mut(), self.caps, self.root)
            .map_err(|e| self.refusal(e))?;
        let rows = census
            .containers
            .first()
            .map_or(&[][..], |root| &root.objects[..]);
        let labels: BTreeMap<(Family, u32), String> = rows
            .iter()
            .filter_map(|row| {
                let family = family_of(&row.obj_type).filter(|f| *f != Family::Dpmac)?;
                Some(((family, row.id), name_of(&row.label).to_owned()))
            })
            .collect();
        let mut dpmacs = BTreeMap::new();
        for dpmac in census.dpmacs.iter().filter(|dpmac| {
            rows.iter()
                .any(|row| row.id == dpmac.id && names::<dpaa2_hal::Dpmac>(&row.obj_type))
        }) {
            let id = DpmacId::new(dpmac.id);
            let attributes = dpmac.detail.attributes;
            let printed = format!(
                "DPMAC ethernet interface: {}\nDPMAC link type: {}\nmaximum supported rate {} Mbps\n{}\n",
                token(&ETH_IF_TOKENS, attributes.eth_if, "eth_if")?,
                token(&LINK_TYPE_TOKENS, attributes.link_type, "link type")?,
                attributes.max_rate,
                dpmac.links.first().map_or_else(String::new, endpoint_line),
            );
            let raw = crate::parse::parse_dpmac_offer(&printed);
            dpmacs.insert(id, dpmac_offer(id, &raw, &labels)?);
        }
        let pools = self.mc_pools()?;
        Ok(Inventory {
            cpus: u32::try_from(default_cores()).unwrap_or(u32::MAX),
            dpmacs,
            labels,
            ceilings: DERIVED_FAMILIES
                .iter()
                .map(|&family| (family, ceiling_of(family, &pools)))
                .collect(),
        })
    }

    /// Answers from the open's firmware assertion; no command is sent.
    fn firmware_version(&self) -> Result<McFirmwareVersion, Error> {
        self.firmware.ok_or_else(|| {
            Error::Backend("the MC firmware version was not read when the portal opened".to_owned())
        })
    }

    fn observe_dpmac(&self, dpmac: DpmacId) -> Result<DpmacObservation, Error> {
        let observed = portal::observe_dpmac(
            &mut *self.carrier.borrow_mut(),
            self.caps,
            dpmac.into_inner(),
            &COUNTERS_1039,
        )
        .map_err(|e| self.refusal(e))?;
        let attributes = observed.attributes;
        let link_token = token(&LINK_TYPE_TOKENS, attributes.link_type, "link type")?;
        let link_type = dpmac_link_type(link_token)
            .and_then(|entry| entry.observed)
            .ok_or_else(|| {
                Error::Parse(format!(
                    "dpmac {dpmac}: link type `{link_token}` outside the typed vocabulary"
                ))
            })?;
        let rows: Vec<(String, u64)> = DPMAC_COUNTERS_1039
            .iter()
            .zip(&observed.counters)
            .map(|(name, &(_, value))| ((*name).to_owned(), value))
            .collect();
        Ok(DpmacObservation {
            eth_if: map_dpmac_eth_if(token(&ETH_IF_TOKENS, attributes.eth_if, "eth_if")?),
            link_type,
            mac: MacAddr::new(observed.mac),
            max_rate: attributes.max_rate,
            counters: classify_dpmac_counters(&rows),
        })
    }

    // A single-family read, carried backend-local: the attributes, each tx queue's priority,
    // and the API version in one dpseci session, the reads restool's `info` and the ADR-0021
    // portal half make between them (portal-carried-surface design D4). The options decode is
    // the shim's own, raw escapes included (dpseci-hardening design D1). This backend is the
    // portal, so the unprivileged `Unobservable` arm never arises here.
    fn observe_dpseci(&self, _container: DprcId, dpseci: ObjectRef) -> Result<DpseciDetail, Error> {
        use dpaa2_hal::families::dpseci::{GetAttributes as DpseciGetAttributes, GetTxQueue};
        let caps = self.caps;
        let (attr, priorities, version) = session::<dpaa2_hal::Dpseci, _, _>(
            &mut *self.carrier.borrow_mut(),
            caps,
            dpseci.ordinal(),
            |handle, carrier| {
                let attr = send(handle, carrier, caps, DpseciGetAttributes)?;
                let priorities = (0..attr.num_tx_queues)
                    .map(|q| send(handle, carrier, caps, GetTxQueue(q)).map(|tx| tx.priority))
                    .collect::<Result<Vec<_>, _>>()?;
                carrier.note("dpseci", "get_api_version");
                let version = settle(
                    dpaa2_hal::Dpseci::api_version(carrier),
                    dpaa2_hal::Capabilities::NONE,
                    caps,
                )?;
                Ok((attr, priorities, version))
            },
        )
        .map_err(|e| self.refusal(e))?;
        Ok(DpseciDetail {
            num_tx_queues: Some(attr.num_tx_queues),
            num_rx_queues: Some(attr.num_rx_queues),
            tx_priorities: priorities,
            portal: dpaa2_api::contract::DpseciPortalReadout::Observed {
                options: decode_dpseci_options(attr.options),
                api_major: version.major,
                api_minor: version.minor,
            },
        })
    }

    // The create composes at the dispatch altitude from the dpni-shape create primitive
    // and dprc's label leg (ruling R3 on bead dpaa2-controlplane-teb.8).
    fn create_dpni(&self, _label: &ConstructName, _cfg: &DpniCfg) -> Result<DpniId, Error> {
        Err(not_carried("create_dpni"))
    }

    fn create_dpni_in(
        &self,
        _container: DprcId,
        _cfg: &DpniCfg,
        _label: &ConstructName,
    ) -> Result<DpniId, Error> {
        Err(not_carried("create_dpni_in"))
    }

    fn connect(&self, dpni: DpniId, dpmac: DpmacId) -> Result<(), Error> {
        // Plug, then connect, in the root as the restool backend does: `dprc assign
        // <root> --object=dpni.N --plugged=1` rides the parent's token with the same
        // container as target (`restool/dprc_commands.c`:1432-1438).
        let (caps, root) = (self.caps, self.root);
        self.in_dprc(root, |dprc, carrier| {
            send(
                dprc,
                carrier,
                caps,
                Assign(root, ObjectType::Dpni, dpni.into_inner(), true),
            )?;
            let end = |object, id| Endpoint {
                object,
                id,
                interface: 0,
            };
            send(
                dprc,
                carrier,
                caps,
                Connect(
                    end(ObjectType::Dpni, dpni.into_inner()),
                    end(ObjectType::Dpmac, dpmac.into_inner()),
                ),
            )
        })
    }

    fn dprc_connect(&self, ancestor: DprcId, dpni: DpniId, peer: ObjectRef) -> Result<(), Error> {
        self.step(&Primitive::Connect {
            ancestor,
            a: dpaa2_api::core::model::Endpoint::new(dpni_ref(dpni), None),
            b: dpaa2_api::core::model::Endpoint::new(peer, None),
        })
    }

    // The far end on the root's session, read back through `dpni info`'s endpoint line.
    fn dprc_get_connection(&self, dpni: DpniId) -> Result<Option<ObjectRef>, Error> {
        let caps = self.caps;
        let end = Endpoint {
            object: ObjectType::Dpni,
            id: dpni.into_inner(),
            interface: 0,
        };
        let link = self.in_dprc(self.root, |dprc, carrier| {
            send(dprc, carrier, caps, GetConnection(end))
        })?;
        Ok(crate::parse::parse_dpni_endpoint(&endpoint_line(&link)))
    }

    // A single-family read, carried backend-local (portal-carried-surface design D4): only
    // bit 0 (up) maps, as restool prints it (ruling R7 on bead dpaa2-controlplane-teb.8).
    fn dpni_get_link_state(&self, dpni: DpniId) -> Result<LinkState, Error> {
        let caps = self.caps;
        let state = session::<Dpni, _, _>(
            &mut *self.carrier.borrow_mut(),
            caps,
            dpni.into_inner(),
            |handle, carrier| send(handle, carrier, caps, GetLinkState),
        )
        .map_err(|e| self.refusal(e))?;
        Ok(if state.up() {
            LinkState::Up
        } else {
            LinkState::Down
        })
    }

    fn set_mac(&self, dpni: DpniId, mac: MacAddr) -> Result<(), Error> {
        let caps = self.caps;
        session::<Dpni, _, _>(
            &mut *self.carrier.borrow_mut(),
            caps,
            dpni.into_inner(),
            |handle, carrier| {
                let attributes = send(handle, carrier, caps, GetAttributes)?;
                DpniActuator::no_mac_filter_guard(attributes)?;
                send(handle, carrier, caps, SetPrimaryMac(mac.octets()))
            },
        )
        .map_err(|e| self.refusal(e))
    }

    // The stamp on the dpni's parent, found as restool's `set-label` finds it.
    fn set_label(&self, dpni: DpniId, label: &ConstructName) -> Result<(), Error> {
        let object = dpni_ref(dpni);
        let parent = self.parent_or_guard::<Dpni>(object)?;
        self.wire_set_label(parent, object, label).map(|_| ())
    }

    // No sync after, as the shim's disconnect (phylink churn window, bead
    // dpaa2-controlplane-dbf.19).
    fn dprc_disconnect(&self, ancestor: DprcId, dpni: DpniId) -> Result<(), Error> {
        self.step(&Primitive::Disconnect {
            ancestor,
            endpoint: dpaa2_api::core::model::Endpoint::new(dpni_ref(dpni), None),
        })
    }

    fn destroy(&self, dpni: DpniId) -> Result<(), Error> {
        // restool's order: the driver guard, the existence check, then the parent
        // (`restool/dpni_commands.c`:1955-1975, `get_parent_dprc_id` at :1894).
        in_use_guard(&self.bus, &dpni.to_string(), "destroyed")?;
        let Some(parent) = self.parent_of::<Dpni>(dpni.into_inner())? else {
            // `find_obj` (`restool/restool.c`:473).
            return Err(Error::RestoolGuard {
                detail: format!("{dpni} does not exist"),
            });
        };
        let caps = self.caps;
        self.in_dprc(parent, |dprc, carrier| {
            send(dprc, carrier, caps, DestroyDpni(dpni.into_inner()))
        })
    }

    fn observe_containers(&self) -> Result<BTreeMap<DprcId, ObservedContainer>, Error> {
        let mut containers = BTreeMap::new();
        for row in self.rows(self.root)? {
            if names::<Dprc>(&row.obj_type) {
                containers.insert(DprcId::new(row.id), self.child(&row)?);
            }
        }
        Ok(containers)
    }

    // An id no root row lists is no child of the root, with no session of its own.
    fn observe_container(&self, id: DprcId) -> Result<Option<ObservedContainer>, Error> {
        let rows = self.rows(self.root)?;
        let row = rows
            .iter()
            .find(|row| names::<Dprc>(&row.obj_type) && row.id == id.into_inner());
        row.map(|row| self.child(row)).transpose()
    }

    // No plug follows: restool cannot plug a dprc.
    fn dprc_create(
        &self,
        parent: DprcId,
        options: dprc::Options,
        label: &ConstructName,
    ) -> Result<DprcId, Error> {
        let label = label
            .as_str()
            .parse::<Label>()
            .map_err(|refusal| Error::Config(format!("label `{label}`: {refusal}")))?;
        let (caps, mask) = (self.caps, dprc_options_mask(options));
        self.in_dprc(parent.into_inner(), |dprc, carrier| {
            send(dprc, carrier, caps, CreateContainer(mask, Some(label)))
        })
        .map(DprcId::new)
    }

    // The wire leg's destroy, with no survival read after it, as the shim makes none.
    fn dprc_destroy(&self, container: DprcId) -> Result<(), Error> {
        self.wire_destroy(ObjectRef::new(Family::Dprc, container.into_inner()))
    }

    // `dprc assign` bears two faces: a move to `child`, or a plug-state change in place
    // (`restool/dprc_commands.c`:1520-1590). restool's combined move-and-plug has no wire
    // primitive, so it is not carried.
    fn dprc_assign(
        &self,
        container: DprcId,
        object: ObjectRef,
        child: Option<DprcId>,
        plugged: Option<bool>,
    ) -> Result<(), Error> {
        match (child, plugged) {
            (Some(child), None) => {
                self.move_guard(container, object)?;
                self.step(&Primitive::Assign {
                    parent: container,
                    object,
                    child,
                })
            }
            (None, Some(plugged)) => self.step(&Primitive::SetPlugged {
                container,
                object,
                plugged,
            }),
            (Some(_), Some(_)) => Err(not_carried("dprc_assign moving and plugging at once")),
            (None, None) => Err(Error::RestoolGuard {
                detail: "change plugged state? --plugged option required".to_owned(),
            }),
        }
    }

    fn dprc_unassign(&self, parent: DprcId, child: DprcId, object: ObjectRef) -> Result<(), Error> {
        self.move_guard(child, object)?;
        self.step(&Primitive::Unassign {
            parent,
            object,
            child,
        })
    }

    fn dprc_set_label(&self, container: DprcId, label: &ConstructName) -> Result<(), Error> {
        let object = ObjectRef::new(Family::Dprc, container.into_inner());
        let parent = self.parent_or_guard::<Dprc>(object)?;
        self.wire_set_label(parent, object, label).map(|_| ())
    }

    // On the child's parent, as restool's `set-locked` (`restool/dprc_commands.c`:1915-1945).
    fn dprc_set_locked(&self, child: DprcId, locked: bool) -> Result<(), Error> {
        let object = ObjectRef::new(Family::Dprc, child.into_inner());
        let parent = self.parent_or_guard::<Dprc>(object)?;
        let caps = self.caps;
        self.in_dprc(parent.into_inner(), |dprc, carrier| {
            send(dprc, carrier, caps, SetLocked(child.into_inner(), locked))
        })
    }

    fn dpbp_create(
        &self,
        _container: Option<DprcId>,
        _label: &ConstructName,
    ) -> Result<ObjectRef, Error> {
        Err(not_carried("dpbp_create"))
    }

    fn dpmcp_create(
        &self,
        _container: Option<DprcId>,
        _label: &ConstructName,
    ) -> Result<ObjectRef, Error> {
        Err(not_carried("dpmcp_create"))
    }

    fn dpcon_create(
        &self,
        _container: Option<DprcId>,
        _priorities: Priorities,
        _label: &ConstructName,
    ) -> Result<ObjectRef, Error> {
        Err(not_carried("dpcon_create"))
    }

    fn dpio_create(
        &self,
        _container: Option<DprcId>,
        _cfg: DpioCfg,
        _label: &ConstructName,
    ) -> Result<ObjectRef, Error> {
        Err(not_carried("dpio_create"))
    }

    // The pool families' destroy: the driver guard, the walk, then the verb on the parent,
    // with no rescan, as `destroy` does (portal-carried-surface design D4).
    fn pool_destroy(&self, object: &ObjectRef) -> Result<(), Error> {
        let pool = [Family::Dpbp, Family::Dpcon, Family::Dpio, Family::Dpmcp];
        if !pool.contains(&object.family()) {
            return Err(not_carried("pool_destroy"));
        }
        self.wire_destroy(*object)
    }

    fn create_dpseci_in(
        &self,
        _container: Option<DprcId>,
        _cfg: &DpseciCfg,
        _label: &ConstructName,
    ) -> Result<ObjectRef, Error> {
        Err(not_carried("create_dpseci_in"))
    }

    // The dpsw destroy's absence witness, the re-open through the attribute read: open of a
    // destroyed id is generic (bead dpaa2-controlplane-teb.11.1, V-FLIP-DPSW-1 rev 1).
    fn destroy_dpseci(&self, _container: Option<DprcId>, dpseci: &ObjectRef) -> Result<(), Error> {
        self.wire_destroy(*dpseci)?;
        match self.observe_dpseci(self.root(), *dpseci) {
            Err(Error::PortalAmbiguous {
                errno: ENAVAIL,
                status,
            }) if status == Some(McStatus::NoResource.code()) => Ok(()),
            Ok(_) => Err(Error::Backend(format!(
                "dpseci destroy reported success but {dpseci} is still present: in a child \
                 container a failed destroy can still report success"
            ))),
            Err(other) => Err(other),
        }
    }

    // A single-family read of the attributes, carried backend-local; the per-interface
    // block stays empty, since restool's per-port reads are its wire chatter, not the typed
    // operation's steps (portal-carried-surface design D4; ruling R-3.3-1 on bead
    // dpaa2-controlplane-teb.9). Each field reads as restool prints and parses it.
    fn observe_dpsw(&self, _container: DprcId, dpsw: ObjectRef) -> Result<DpswDetail, Error> {
        use dpaa2_api::families::dpsw::{
            FdbAgingTime, MaxFdbEntries, MaxFdbMcGroups, MaxFdbs, MaxVlans, NumIfs,
        };
        let caps = self.caps;
        let a = session::<dpaa2_hal::Dpsw, _, _>(
            &mut *self.carrier.borrow_mut(),
            caps,
            dpsw.ordinal(),
            |handle, carrier| {
                send(
                    handle,
                    carrier,
                    caps,
                    dpaa2_hal::families::dpsw::GetAttributes,
                )
            },
        )
        .map_err(|e| self.refusal(e))?;
        Ok(DpswDetail {
            num_ifs: NumIfs::new(a.num_ifs).ok(),
            max_vlans: MaxVlans::new(a.max_vlans).ok(),
            max_fdbs: MaxFdbs::new(u16::from(a.max_fdbs)).ok(),
            max_fdb_entries: MaxFdbEntries::new(a.max_fdb_entries).ok(),
            fdb_aging_time: FdbAgingTime::new(a.fdb_aging_time).ok(),
            max_fdb_mc_groups: MaxFdbMcGroups::new(a.max_fdb_mc_groups).ok(),
            // restool prints each enum two-way, the named value against everything else
            // (`restool/dpsw_commands.c`:612-619).
            component_type: Some(if a.component() == 0 {
                ComponentType::CVlan
            } else {
                ComponentType::SVlan
            }),
            flooding_cfg: Some(if a.flooding() == 1 {
                FloodingCfg::PerFdb
            } else {
                FloodingCfg::PerVlan
            }),
            broadcast_cfg: Some(if a.broadcast() == 1 {
                BroadcastCfg::PerFdb
            } else {
                BroadcastCfg::PerObject
            }),
            mem_size: Some(a.mem_size),
            options: u32::try_from(a.options).ok().map(decode_dpsw_options),
            ifaces: BTreeMap::new(),
        })
    }

    fn create_dpsw_in(
        &self,
        _container: Option<DprcId>,
        _cfg: &DpswCfg,
        _label: &ConstructName,
    ) -> Result<ObjectRef, Error> {
        Err(not_carried("create_dpsw_in"))
    }

    // The wire destroy, then one own-family re-open as the absence witness (ruling R-3.3-2,
    // bead dpaa2-controlplane-teb.9): a destroyed id's open refuses ENAVAIL, judged
    // NO_RESOURCE (`models/board/V-FLIP-DPSW-1/corpus/capture-deadopen-portal.mc`, rev 1).
    fn destroy_dpsw(&self, container: Option<DprcId>, dpsw: &ObjectRef) -> Result<(), Error> {
        self.wire_destroy(*dpsw)?;
        match self.observe_dpsw(container.unwrap_or_else(|| self.root()), *dpsw) {
            Err(Error::PortalAmbiguous {
                errno: ENAVAIL,
                status,
            }) if status == Some(McStatus::NoResource.code()) => Ok(()),
            Ok(_) => Err(Error::Backend(format!(
                "dpsw destroy reported success but {dpsw} is still present \
                 (silent child-container destroy, docs/baseline/dpsw.md)"
            ))),
            Err(other) => Err(other),
        }
    }

    fn create_dpdmux_in(
        &self,
        _container: Option<DprcId>,
        _cfg: &DpdmuxCfg,
        _label: &ConstructName,
    ) -> Result<ObjectRef, Error> {
        Err(not_carried("create_dpdmux_in"))
    }

    // The dpsw destroy's absence witness, the re-open through the attribute read: open of a
    // destroyed id is generic (bead dpaa2-controlplane-teb.10.1, V-FLIP-DPSW-1 rev 1).
    fn destroy_dpdmux(&self, _container: Option<DprcId>, dpdmux: &ObjectRef) -> Result<(), Error> {
        self.wire_destroy(*dpdmux)?;
        match self.read_dpdmux_attributes(*dpdmux) {
            Err(Error::PortalAmbiguous {
                errno: ENAVAIL,
                status,
            }) if status == Some(McStatus::NoResource.code()) => Ok(()),
            Ok(_) => Err(Error::Backend(format!(
                "dpdmux destroy reported success but {dpdmux} is still present: in a child \
                 container a failed destroy can still report success"
            ))),
            Err(other) => Err(other),
        }
    }

    fn observe_dpdmux(
        &self,
        _container: DprcId,
        _dpdmux: ObjectRef,
    ) -> Result<DpdmuxDetail, Error> {
        Err(not_carried("observe_dpdmux"))
    }

    fn connect_switch_port(
        &self,
        ancestor: DprcId,
        dpsw: ObjectRef,
        ifx: u32,
        peer: ObjectRef,
    ) -> Result<(), Error> {
        self.step(&port_connect(ancestor, dpsw, ifx, peer))
    }

    fn connect_demux_port(
        &self,
        ancestor: DprcId,
        dpdmux: ObjectRef,
        ifx: u32,
        peer: ObjectRef,
    ) -> Result<(), Error> {
        self.step(&port_connect(ancestor, dpdmux, ifx, peer))
    }

    // One container's rows of `family`, dprc-credited (ruling R-3.7-1). Drawn-ness has no
    // row field, so it reads undrawn, as the shim does (pool-objects design D10).
    fn observe_pool(
        &self,
        container: Option<DprcId>,
        family: Family,
    ) -> Result<Vec<ObservedPoolObject>, Error> {
        Ok(self
            .observe_objects(container)?
            .into_iter()
            .filter(|row| row.object.family() == family)
            .collect())
    }

    // Every row of a family the library knows, in listing order (nested-cli task 4.1.1).
    fn observe_objects(&self, container: Option<DprcId>) -> Result<Vec<ObservedPoolObject>, Error> {
        let container = container.map_or(self.root, DprcId::into_inner);
        Ok(self
            .rows(container)?
            .iter()
            .filter_map(|row| {
                Some(ObservedPoolObject {
                    object: ObjectRef::new(family_of(&row.obj_type)?, row.id),
                    label: RawLabel::from(name_of(&row.label)),
                    plugged: plugged(row),
                    drawn: false,
                })
            })
            .collect())
    }
}

/// A NUL-padded label field as a construct name; an empty field is no label.
fn label_of(field: &[u8; 16]) -> Option<ConstructName> {
    let text = field.split(|&byte| byte == 0).next().unwrap_or_default();
    (!text.is_empty()).then(|| ConstructName::from(String::from_utf8_lossy(text).as_ref()))
}

#[cfg(test)]
mod tests {
    use dpaa2_api::contract::fake::FakeBackend;
    use std::collections::VecDeque;

    use dpaa2_hal::{Capabilities, CommandId, Family as _};
    use dpaa2_trace::Outcome;

    use super::*;
    use crate::retry::{NoSleep, PORTAL_OPEN_ATTEMPTS, PORTAL_OPEN_BACKOFF};
    use crate::{RestoolMc, RunOutcome, Runner};

    // An open collision (EINVAL on the board, EBUSY as drift) reads busy at once, for the
    // outer retry to own; any other open error returns verbatim (V-CONC-1,
    // portal-evidence-hardening D3).
    /// Probes `device` through opens that fail with `errnos` in turn, then succeed.
    fn probe(errnos: &[i32]) -> Result<(), Error> {
        let mut errnos = errnos.iter();
        probe_device(
            "/dev/dprc.1",
            |_| {
                errnos.next().map_or(Ok(()), |&errno| {
                    Err(std::io::Error::from_raw_os_error(errno))
                })
            },
            &NoSleep,
        )
    }

    #[test]
    fn a_root_probe_collision_that_clears_proceeds() {
        assert!(probe(&[22]).is_ok());
    }

    #[test]
    fn a_root_probe_collision_that_persists_reads_portal_busy() {
        let err = probe(&[22; PORTAL_OPEN_ATTEMPTS as usize]).unwrap_err();
        assert!(
            matches!(err, Error::PortalBusy { attempts, .. } if attempts == PORTAL_OPEN_ATTEMPTS),
            "{err:?}"
        );
    }

    #[test]
    fn a_root_probe_that_cannot_open_keeps_the_system_reason() {
        let err = probe(&[13]).unwrap_err();
        assert!(
            matches!(&err, Error::Io(e) if e.to_string().starts_with("Permission denied")),
            "{err:?}"
        );
    }

    #[test]
    fn a_colliding_open_reads_busy_and_another_error_returns_verbatim() {
        const EINVAL: i32 = 22;
        const EBUSY: i32 = 16;
        const ENOENT: i32 = 2;
        let read = |errno| open_refusal(std::io::Error::from_raw_os_error(errno));
        assert!(matches!(read(EINVAL), TransportRefusal::Busy));
        assert!(matches!(read(EBUSY), TransportRefusal::Busy));
        assert!(
            matches!(read(ENOENT), TransportRefusal::Io(e) if e.raw_os_error() == Some(ENOENT))
        );
    }

    /// Records every sent frame and answers each with one scripted version.
    struct VersionAnswering {
        sent: Vec<Frame>,
        version: (u32, u32, u32),
    }

    impl Carrier for &mut VersionAnswering {
        fn carry(&mut self, frame: Frame) -> Result<ResponseFrame, TransportRefusal> {
            self.sent.push(frame);
            let (major, minor, revision) = self.version;
            // `struct dpmng_rsp_get_version`: le32 revision, major, minor from params byte 0.
            let mut response = ResponseFrame::new(0, 0);
            response.set_param_u32(0, revision);
            response.set_param_u32(4, major);
            response.set_param_u32(8, minor);
            Ok(response)
        }
    }

    // A mismatched firmware refuses the seat naming both versions, after the one
    // GET_VERSION and nothing more; the built-for firmware seats (ADR-0004 §4).
    #[test]
    fn the_firmware_assertion_refuses_a_mismatch_after_one_frame() {
        let mut mismatched = VersionAnswering {
            sent: Vec::new(),
            version: (10, 37, 0),
        };
        let mut once = Some(&mut mismatched);
        let refusal = assert_firmware(|| once.take().expect("one open"), "/dev/dprc.1")
            .map(|_| ())
            .unwrap_err()
            .to_string();
        assert!(
            refusal.contains("10.37.0") && refusal.contains("10.39.0"),
            "{refusal}"
        );
        assert_eq!(mismatched.sent.len(), 1);

        let mut matching = VersionAnswering {
            sent: Vec::new(),
            version: (10, 39, 0),
        };
        let mut once = Some(&mut matching);
        assert!(assert_firmware(|| once.take().expect("one open"), "/dev/dprc.1").is_ok());
        assert_eq!(matching.sent.len(), 1);
    }

    // A firmware read whose collision outlasts the shared bound is the portal-busy error, as
    // a busy carried command is (V-CONC-1).
    #[test]
    fn a_busy_firmware_assertion_reads_portal_busy() {
        struct Busy;
        impl Carrier for Busy {
            fn carry(&mut self, _: Frame) -> Result<ResponseFrame, TransportRefusal> {
                Err(TransportRefusal::Busy)
            }
        }
        let Err(err) = assert_firmware(|| Busy, "/dev/dprc.1") else {
            panic!("a busy portal asserted");
        };
        assert!(
            matches!(err, Error::PortalBusy { attempts, .. } if attempts == PORTAL_OPEN_ATTEMPTS),
            "{err:?}"
        );
    }

    // The startup probe fails fast on a missing node with the io error verbatim: only a
    // collision retries (bead dpaa2-controlplane-f59).
    #[test]
    fn a_missing_portal_node_refuses_the_open_at_once() {
        let started = std::time::Instant::now();
        let Err(why) = PortalMc::open(DprcId::new(4_294_967_295)) else {
            panic!("a missing portal node opened");
        };
        assert!(
            matches!(&why, Error::Io(e) if e.kind() == std::io::ErrorKind::NotFound),
            "{why:?}"
        );
        assert!(started.elapsed() < PORTAL_OPEN_BACKOFF, "the open retried");
    }

    // A far end reads as restool prints and parses it: no link and a switch peer (printed
    // with its interface) read absent, as does a peer past interface 0, which prints no line.
    #[test]
    fn a_far_end_reads_as_restool_parses_its_endpoint_line() {
        let read = |peer: &str, interface, state| {
            let mut ep2_type = [0; 16];
            ep2_type[..peer.len()].copy_from_slice(peer.as_bytes());
            let link = DprcConnection {
                ep2_id: 3,
                ep2_interface_id: interface,
                ep2_type,
                state,
            };
            crate::parse::parse_dpni_endpoint(&endpoint_line(&link))
        };
        assert_eq!(read("dpmac", 0, 1), Some(ObjectRef::new(Family::Dpmac, 3)));
        assert_eq!(read("dpni", 0, 0), Some(ObjectRef::new(Family::Dpni, 3)));
        assert_eq!(read("", 0, -1), None);
        assert_eq!(read("dpsw", 1, 1), None);
        assert_eq!(read("dpni", 1, 1), None);
    }

    const HELD: HeldCapabilities = HeldCapabilities {
        effective: Capabilities::NET_ADMIN,
    };

    /// A carrier that answers from a script of refusals, then with empty status-only frames.
    struct FakeMc {
        refusals: VecDeque<TransportRefusal>,
        carries: usize,
    }

    impl FakeMc {
        fn new(refusals: impl IntoIterator<Item = TransportRefusal>) -> Self {
            Self {
                refusals: refusals.into_iter().collect(),
                carries: 0,
            }
        }
    }

    impl Carrier for FakeMc {
        fn carry(&mut self, _frame: Frame) -> Result<ResponseFrame, TransportRefusal> {
            self.carries += 1;
            self.refusals
                .pop_front()
                .map_or_else(|| Ok(ResponseFrame::new(0, 0)), Err)
        }
    }

    impl NamedCarrier for FakeMc {}

    /// A retrying carrier over `refusals` that does not pause between attempts.
    fn retrying(refusals: impl IntoIterator<Item = TransportRefusal>) -> Retrying<FakeMc, NoSleep> {
        Retrying {
            inner: FakeMc::new(refusals),
            policy: NoSleep,
            busy: Arc::default(),
        }
    }

    /// Opens and closes one dprc session over `carrier`.
    fn open_close(carrier: &mut Retrying<FakeMc, NoSleep>) -> Result<(), PortalError> {
        session::<Dprc, _, _>(carrier, HELD, 1, |_, _| Ok(()))
    }

    // A busy window that clears in time resends the open, then closes.
    #[test]
    fn busy_twice_then_answered_carries_three_opens() {
        let mut carrier = retrying([TransportRefusal::Busy, TransportRefusal::Busy]);
        assert!(open_close(&mut carrier).is_ok());
        assert_eq!(carrier.inner.carries, 3 + 1);
    }

    // object-mutations task 3.9.1: the portal answers the root it was built with.
    #[test]
    fn root_answers_the_container_the_portal_was_built_with() {
        for root in [1, 5] {
            let backend = PortalMc::new(
                FakeMc::new(std::iter::empty()),
                HELD,
                root,
                FslMcSysfs::new(DprcId::new(root).to_string()),
                Provenance::ObservedFake,
            );
            assert_eq!(backend.root(), DprcId::new(root));
        }
    }

    // A busy window that never clears surfaces restool's typed give-up.
    #[test]
    fn busy_window_exhaustion_is_portal_busy() {
        let backend = PortalMc::new(
            FakeMc::new((0..PORTAL_OPEN_ATTEMPTS).map(|_| TransportRefusal::Busy)),
            HELD,
            1,
            FslMcSysfs::new("dprc.1"),
            Provenance::ObservedFake,
        );
        let err = backend.observe().expect_err("the busy window never clears");
        assert!(
            matches!(err, Error::PortalBusy { attempts, .. } if attempts == PORTAL_OPEN_ATTEMPTS),
            "{err:?}"
        );
        assert_eq!(backend.carrier().carries, PORTAL_OPEN_ATTEMPTS as usize);
    }

    // A portal built without the open's assertion claims no version and sends nothing
    // (nested-cli task 4.1).
    #[test]
    fn a_portal_built_without_the_assertion_has_no_firmware_version() {
        let backend = PortalMc::new(
            FakeMc::new([]),
            HELD,
            1,
            FslMcSysfs::new("dprc.1"),
            Provenance::ObservedFake,
        );
        let error = backend.firmware_version().expect_err("nothing was read");
        assert!(
            matches!(&error, Error::Backend(why) if why.contains("not read")),
            "{error:?}"
        );
        assert_eq!(backend.carrier().carries, 0);
    }

    thread_local! {
        static OPENS: Cell<u32> = const { Cell::new(0) };
    }

    /// Observes through the production stack over a portal another opener never frees,
    /// returning the refusal and the opens it cost.
    fn held_portal_leg() -> (Error, u32) {
        const EINVAL: i32 = 22;
        let held = ReopeningPortal {
            device: "/dev/dprc.1".to_owned(),
            open: |_| {
                OPENS.with(|opens| opens.set(opens.get() + 1));
                Err(std::io::Error::from_raw_os_error(EINVAL))
            },
        };
        let backend = PortalMc::new(
            held,
            HELD,
            1,
            FslMcSysfs::new("dprc.1"),
            Provenance::ObservedFake,
        );
        let err = backend.observe().expect_err("the portal never frees");
        (err, OPENS.with(Cell::get))
    }

    // A portal another opener never frees costs the shared bound of opens in total under
    // the production stack, and the give-up reports the opens that ran (review finding
    // F-F, portal-evidence-hardening D4).
    #[test]
    fn a_held_portal_costs_the_shared_bound_in_total() {
        let (err, opens) = held_portal_leg();
        assert_eq!(
            opens, PORTAL_OPEN_ATTEMPTS,
            "total opens across every layer"
        );
        assert!(
            matches!(err, Error::PortalBusy { attempts, .. } if attempts == opens),
            "{err:?}"
        );
    }

    /// A restool whose every run collides at `open()`, counting the runs.
    struct HeldRestool(Cell<u32>);

    impl Runner for HeldRestool {
        fn run(&self, _args: &[&str]) -> Result<String, Error> {
            unreachable!("the shim captures every run")
        }

        fn run_capture(&self, _args: &[&str]) -> Result<RunOutcome, Error> {
            self.0.set(self.0.get() + 1);
            Ok(RunOutcome {
                stdout: String::new(),
                stderr: "error: open() failed : Invalid argument".to_owned(),
                code: Some(1),
            })
        }
    }

    // The same held portal through the restool leg exhausts after the same total with the
    // same typed refusal (portal-evidence-hardening D4).
    #[test]
    fn both_backends_exhaust_a_held_portal_identically() {
        let (portal, opens) = held_portal_leg();
        let restool = RestoolMc::with_runner(HeldRestool(Cell::new(0)), DprcId::new(1));
        let refused = restool.observe().expect_err("the portal never frees");
        let runs = restool.runner().0.get();
        assert_eq!(runs, opens, "the same total attempts");
        for err in [portal, refused] {
            assert!(
                matches!(err, Error::PortalBusy { attempts, .. } if attempts == runs),
                "{err:?}"
            );
        }
    }

    // The busy refusal maps to the restool-equivalent typed refusal.
    #[test]
    fn busy_refusal_maps_to_portal_busy() {
        let err = api_error(
            PortalError::Refused(Refusal::Transport(Transport::Busy)),
            PORTAL_OPEN_ATTEMPTS,
        );
        assert!(
            matches!(err, Error::PortalBusy { attempts, .. } if attempts == PORTAL_OPEN_ATTEMPTS),
            "{err:?}"
        );
    }

    // An errno the kernel pre-judged from an MC status stays a typed ambiguous refusal
    // (mc-portal-backend design D9; V-FLIP-DPMAC-1 rev1).
    #[test]
    fn ambiguous_refusal_maps_to_portal_ambiguous() {
        let err = api_error(
            PortalError::Refused(Refusal::Ambiguous {
                firmware: Some(McStatus::InvalidState),
                transport: Transport::Kernel(19),
            }),
            1,
        );
        assert!(
            matches!(
                err,
                Error::PortalAmbiguous {
                    errno: 19,
                    status: Some(0x0c)
                }
            ),
            "{err:?}"
        );
    }

    // An allowlist refusal is decided, so it is never resent.
    #[test]
    fn allowlist_denial_is_not_retried() {
        let mut carrier = retrying([TransportRefusal::WhitelistDenied]);
        assert!(open_close(&mut carrier).is_err());
        assert_eq!(carrier.inner.carries, 1);
    }

    // Spec "A busy-retried send journals every attempt": two busy refusals then an
    // answer are three open attempts in wire order, and the capture view keeps the
    // answered one (mc-portal-backend design D18).
    #[test]
    fn a_busy_retried_open_journals_every_attempt_and_one_pair() {
        let backend = PortalMc::new(
            FakeMc::new([TransportRefusal::Busy, TransportRefusal::Busy]),
            HELD,
            1,
            FslMcSysfs::new("dprc.1"),
            Provenance::ObservedFake,
        )
        .with_queues(1);
        let create = backend.actuate(&Primitive::Create {
            family: Family::Dpni,
            container: FakeBackend::DEFAULT_ROOT,
            flags: None,
            shape: Some(CreateShape::Dpni(DpniCfg::defaults())),
        });
        assert!(
            matches!(create.outcome, Ok(Ok(_))),
            "the busy window clears"
        );
        let attempts = backend.drain_attempts();
        let busy = Outcome::Refused { errno: 16 };
        let named: Vec<_> = attempts
            .iter()
            .map(|a| {
                (
                    a.family,
                    a.verb,
                    a.seq,
                    matches!(a.outcome, Outcome::Answered(_)),
                )
            })
            .collect();
        assert_eq!(
            named,
            [
                ("dprc", "open", 0, false),
                ("dprc", "open", 1, false),
                ("dprc", "open", 2, true),
                ("dpni", "create", 3, true),
                ("dprc", "close", 4, true),
            ]
        );
        assert_eq!((attempts[0].outcome, attempts[1].outcome), (busy, busy));
        assert!(
            attempts[..3]
                .iter()
                .all(|a| a.command == attempts[2].command)
        );
        let captures: Vec<_> = attempts.iter().filter_map(Attempt::capture).collect();
        let seqs: Vec<_> = captures.iter().map(|c| (c.verb, c.seq)).collect();
        assert_eq!(seqs, [("open", 2), ("create", 3), ("close", 4)]);
        assert_eq!(backend.carrier().carries, 2 + 3);
        assert_eq!(backend.drain_attempts(), []);
    }

    /// Every attempt an attached exporter is fed.
    #[derive(Default)]
    struct Seen(Vec<Attempt>);

    impl dpaa2_trace::Exporter for Seen {
        fn export(&mut self, attempts: &[Attempt]) {
            self.0.extend_from_slice(attempts);
        }
    }

    // A session discards the frames of the one before from the drain, never from an
    // attached exporter (ADR-0027).
    #[test]
    fn an_attached_exporter_keeps_the_sessions_the_drain_discards() {
        let seen = std::rc::Rc::new(RefCell::new(Seen::default()));
        let backend = PortalMc::new(
            FakeMc::new([]),
            HELD,
            1,
            FslMcSysfs::new("dprc.1"),
            Provenance::ObservedFake,
        )
        .with_queues(1)
        .with_exporter(seen.clone());
        let create = Primitive::Create {
            family: Family::Dpni,
            container: FakeBackend::DEFAULT_ROOT,
            flags: None,
            shape: Some(CreateShape::Dpni(DpniCfg::defaults())),
        };
        backend.actuate(&create);
        backend.actuate(&create);
        let seqs = |attempts: &[Attempt]| -> Vec<u64> { attempts.iter().map(|a| a.seq).collect() };
        assert_eq!(seqs(&seen.borrow().0), [0, 1, 2, 3, 4, 5]);
        assert_eq!(seqs(&backend.drain_attempts()), [3, 4, 5]);
    }

    // Spec "A refused send journals its frame and errno": the allowlist refusal draws
    // no answer, so it journals as one refused attempt and no capture.
    #[test]
    fn a_refused_send_journals_its_frame_and_errno() {
        let backend = PortalMc::new(
            FakeMc::new([TransportRefusal::WhitelistDenied]),
            HELD,
            1,
            FslMcSysfs::new("dprc.1"),
            Provenance::ObservedFake,
        );
        backend.observe().expect_err("the open is refused");
        let attempts = backend.drain_attempts();
        assert_eq!(attempts.len(), 1);
        assert_eq!((attempts[0].family, attempts[0].verb), ("dprc", "open"));
        assert_eq!(attempts[0].command[6..8], [0x51, 0x80], "DPRC_OPEN");
        assert_eq!(attempts[0].outcome, Outcome::Refused { errno: 13 });
        assert_eq!(attempts[0].capture(), None);
    }

    // A timed-out command may have run, so it is never resent.
    #[test]
    fn timeout_is_not_retried() {
        let mut carrier = retrying([TransportRefusal::TimedOut]);
        assert!(open_close(&mut carrier).is_err());
        assert_eq!(carrier.inner.carries, 1);
    }

    // A portal-forced create naming raw restool flags is refused typed, the limitation
    // named, and nothing reaches the carrier (mc-portal-backend design D16).
    #[test]
    fn restool_create_flags_refuse_by_name_on_the_portal() {
        let backend = PortalMc::new(
            FakeMc::new([]),
            HELD,
            1,
            FslMcSysfs::new("dprc.1"),
            Provenance::ObservedFake,
        );
        let a = WireControl::actuate(
            &backend,
            &Primitive::Create {
                family: Family::Dpio,
                container: FakeBackend::DEFAULT_ROOT,
                flags: Some(dpaa2_api::contract::RestoolCreateFlags::new(vec![
                    "--channel-mode=DPIO_NO_CHANNEL".to_owned(),
                ])),
                shape: None,
            },
        );
        assert!(
            matches!(
                a.outcome,
                Ok(Err(Error::NotCarried {
                    method: "create with restool create flags"
                }))
            ),
            "{:?}",
            a.outcome
        );
        assert_eq!(backend.carrier().carries, 0);
    }

    // ---- wire-primitive leg (mc-portal-backend design D16) ----

    /// The token every echo session answers with.
    const ECHO_TOKEN: u16 = 0x0042;

    /// The id every echoed create reads back.
    const CREATED: u32 = 42;

    /// An echo-seeding carrier: each answer starts from the request's params, as the
    /// uapi hands the caller's buffer back. Opens mint one token, `GET_OBJ` lists
    /// `rows` in every container, creates read back [`CREATED`], a command whose
    /// word is `refuse` answers that firmware status, and a `canned` word writes its
    /// bytes at its params offset.
    struct EchoMc {
        rows: Vec<(&'static str, u32)>,
        refuse: Option<(CommandId, u8)>,
        canned: Vec<(CommandId, usize, &'static [u8])>,
        sent: Vec<Frame>,
    }

    impl EchoMc {
        fn new(rows: Vec<(&'static str, u32)>) -> Self {
            Self {
                rows,
                refuse: None,
                canned: Vec::new(),
                sent: Vec::new(),
            }
        }

        /// The sent frames other than session opens and closes and the census walk.
        fn verbs(&self) -> Vec<Frame> {
            let chatter = [
                Dprc::OPEN,
                Dpni::OPEN,
                CommandId::v1(0x800),
                dpaa2_hal::families::dprc::GetObjCount::ID,
                dpaa2_hal::families::dprc::GetObj::ID,
            ];
            self.sent
                .iter()
                .filter(|f| !chatter.contains(&f.command_id()))
                .copied()
                .collect()
        }
    }

    impl Carrier for EchoMc {
        fn carry(&mut self, frame: Frame) -> Result<ResponseFrame, TransportRefusal> {
            self.sent.push(frame);
            let word = frame.command_id();
            if let Some((refused, status)) = self.refuse
                && refused == word
            {
                return Ok(ResponseFrame::new(status, frame.token()));
            }
            let mut answer = ResponseFrame::new(0, frame.token());
            for at in 0..56 {
                answer.set_param_u8(at, frame.param_u8(at));
            }
            if word == Dprc::OPEN || word == Dpni::OPEN {
                answer = ResponseFrame::new(0, ECHO_TOKEN);
            } else if word == dpaa2_hal::families::dprc::GetObjCount::ID {
                answer.set_param_u32(4, u32::try_from(self.rows.len()).expect("rows"));
            } else if word == dpaa2_hal::families::dprc::GetObj::ID {
                let (ty, id) = self.rows[frame.param_u32(0) as usize];
                answer.set_param_u32(4, id);
                answer.set_param_u32(12, 0);
                for at in 0..16 {
                    answer.set_param_u8(24 + at, *ty.as_bytes().get(at).unwrap_or(&0));
                    answer.set_param_u8(40 + at, 0);
                }
            } else if CREATES.contains(&word) {
                answer.set_param_u32(0, CREATED);
            }
            for (canned, at, bytes) in &self.canned {
                if *canned == word {
                    for (offset, byte) in bytes.iter().enumerate() {
                        answer.set_param_u8(at + offset, *byte);
                    }
                }
            }
            Ok(answer)
        }
    }

    /// Every child-create word the table sends, and the dpmac create.
    const CREATES: [CommandId; 9] = [
        CreateDpbp::ID,
        CreateDpmac::ID,
        CreateDpmcp::ID,
        CreateDpcon::ID,
        CreateDpio::ID,
        CreateDpni::ID,
        CreateDpseci::ID,
        CreateDpsw::ID,
        CreateDpdmux::ID,
    ];

    fn echo_portal(rows: Vec<(&'static str, u32)>) -> PortalMc<EchoMc> {
        PortalMc::new(
            EchoMc::new(rows),
            HELD,
            1,
            FslMcSysfs::new("dprc.1").with_devices_root("/nonexistent"),
            Provenance::ObservedFake,
        )
    }

    // Each declared probe act sends its one hal frame beside the session chatter (ruling
    // R-7.1-1 on bead dpaa2-controlplane-lvt1.16).
    #[test]
    fn each_probe_act_sends_its_one_frame() {
        let backend = echo_portal(vec![]);
        let create = DpaiopCreate {
            aiop_id: 0,
            aiop_container_id: 1,
        };
        for (act, word) in [
            (ProbeAct::CreateDpaiop(create), CreateDpaiop::ID),
            (ProbeAct::DestroyDpaiop(0), DestroyDpaiop::ID),
            (ProbeAct::OpenDpaiop(0), CommandId::v1(0x80a)),
            (ProbeAct::DpaiopApiVersion, CommandId::v1(0xa0a)),
            (ProbeAct::CreateDprtc, CreateDprtc::ID),
        ] {
            let before = backend.carrier().verbs().len();
            assert!(backend.fire_probe(act).is_ok(), "{act:?}");
            let verbs = backend.carrier().verbs();
            assert_eq!(verbs.len(), before + 1, "{act:?}");
            assert_eq!(verbs[before].command_id(), word, "{act:?}");
            if act == ProbeAct::DpaiopApiVersion {
                assert_eq!(verbs[before].token(), 0, "get_api_version rides token 0");
            }
        }
    }

    // A refused probe comes back as the api error, its frame left in the capture log.
    #[test]
    fn a_refused_probe_is_an_error_with_its_frame_captured() {
        let mut carrier = EchoMc::new(vec![]);
        carrier.refuse = Some((CommandId::v1(0x80a), 0x8));
        let backend = PortalMc::new(
            carrier,
            HELD,
            1,
            FslMcSysfs::new("dprc.1").with_devices_root("/nonexistent"),
            Provenance::ObservedFake,
        );
        assert!(backend.fire_probe(ProbeAct::OpenDpaiop(0)).is_err());
        assert_eq!(backend.drain_captures().len(), 1, "the open alone");
    }

    fn api_endpoint(
        family: Family,
        id: u32,
        interface: Option<u32>,
    ) -> dpaa2_api::core::model::Endpoint {
        dpaa2_api::core::model::Endpoint::new(ObjectRef::new(family, id), interface)
    }

    // Every ledger family the hal can create and destroy rides the portal: the create
    // sends restool's flag-less operands and reads back the id, the destroy finds the
    // parent and sends the family's verb there.
    #[test]
    fn the_portal_creates_and_destroys_every_table_family() {
        for &family in CHILD_FAMILIES {
            let backend = echo_portal(vec![(family.as_str(), 3)]);
            let created = backend.actuate(&Primitive::Create {
                family,
                container: FakeBackend::DEFAULT_ROOT,
                flags: None,
                shape: None,
            });
            assert!(
                matches!(created.outcome, Ok(Ok(Applied::Created(o))) if o == ObjectRef::new(family, CREATED)),
                "{family:?}: {:?}",
                created.outcome
            );
            let destroyed = backend.actuate(&Primitive::Destroy {
                object: ObjectRef::new(family, 3),
            });
            assert!(
                matches!(destroyed.outcome, Ok(Ok(Applied::Done))),
                "{family:?}"
            );
            let verbs = backend.carrier().verbs();
            assert_eq!(verbs.len(), 2, "{family:?}: one create, one destroy");
            assert!(CREATES.contains(&verbs[0].command_id()), "{family:?}");
            assert_eq!(
                verbs[1].param_u32(0),
                3,
                "{family:?}: the destroy names the id"
            );
        }
    }

    // A census dpni carries its primary MAC and its attributes under restool's
    // honest-gap mapping: an out-of-envelope field leaves no observation, the MAC stays
    // (mc-portal-backend design D19; bead dpaa2-controlplane-lah.27.1).
    #[test]
    fn an_observed_dpni_carries_its_mac_and_mapped_attributes() {
        // evidence `V-DPDMUX-4/capture-01-step-1-staging-dry-run@L1351`.
        // evidence `V-DPDMUX-4/capture-01-step-1-staging-dry-run@L1359`.
        const ATTR: [u8; 21] = [
            0x00, 0x00, 0x00, 0x00, 0x10, 0x01, 0x10, 0x01, 0x00, 0x01, 0x00, 0x00, 0x40, 0x00,
            0x00, 0x00, 0x00, 0x38, 0x00, 0x0c, 0x01,
        ];
        // The same answer with num_queues 33, past the 1..=32 envelope.
        const WIDE: [u8; 21] = [
            0x00, 0x00, 0x00, 0x00, 0x21, 0x01, 0x10, 0x01, 0x00, 0x01, 0x00, 0x00, 0x40, 0x00,
            0x00, 0x00, 0x00, 0x38, 0x00, 0x0c, 0x01,
        ];
        const MAC: [u8; 6] = [0x2d, 0x96, 0x04, 0xb4, 0x63, 0xd0];
        for (attributes, mapped) in [(&ATTR, true), (&WIDE, false)] {
            let mut backend = echo_portal(vec![("dpni", 0)]);
            backend.carrier.get_mut().inner.inner.canned = vec![
                (dpaa2_hal::families::dpni::GetAttributes::ID, 0, attributes),
                (dpaa2_hal::families::dpni::GetPrimaryMac::ID, 2, &MAC),
            ];
            let topology = backend.observe().unwrap();
            let [dpni] = &topology.dpnis[..] else {
                panic!("one dpni");
            };
            assert_eq!(
                dpni.mac,
                Some(MacAddr::new([0xd0, 0x63, 0xb4, 0x04, 0x96, 0x2d]))
            );
            let observation = dpni.cfg_observation.as_ref();
            assert_eq!(observation.is_some(), mapped);
            if let Some(observation) = observation {
                assert_eq!(
                    (
                        observation.num_queues.get(),
                        observation.num_tcs.get(),
                        observation.mac_filter_entries.get(),
                        observation.fs_entries.get(),
                        observation.num_ceetm_ch.get(),
                        observation.num_cgs.get(),
                    ),
                    (16, 1, 16, 64, 1, 1)
                );
            }
        }
    }

    // A destroy is two portal sessions — the parent walk, then the destroy on the
    // parent — and the step's captures keep both, drained once at step end; frames
    // left by an earlier call never ride in (mc-portal-backend design D10).
    #[test]
    fn a_wire_step_keeps_every_session_it_opens() {
        let backend = echo_portal(vec![("dpbp", 3)]);
        backend.observe().unwrap();
        let destroyed = backend.actuate(&Primitive::Destroy {
            object: ObjectRef::new(Family::Dpbp, 3),
        });
        assert!(matches!(destroyed.outcome, Ok(Ok(Applied::Done))));
        let captures = backend.drain_captures();
        let sent = backend.carrier().sent.clone();
        let step = &sent[sent.len() - captures.len()..];
        assert_eq!(
            captures.iter().map(|c| c.command).collect::<Vec<_>>(),
            step.iter().map(Frame::bytes).collect::<Vec<_>>(),
            "the captures are exactly the step's frames"
        );
        let opens = step.iter().filter(|f| f.command_id() == Dprc::OPEN).count();
        assert!(opens >= 2, "both sessions kept");
        assert_eq!(backend.drain_captures(), [], "drained once");
    }

    // The flag-less create operands are restool's default table over its zeroed cfg,
    // read back through the hal's own operand decode.
    #[test]
    fn flagless_creates_send_the_restool_default_operands() {
        let backend = echo_portal(vec![]);
        for family in [
            Family::Dpio,
            Family::Dpsw,
            Family::Dpseci,
            Family::Dpcon,
            Family::Dpdmux,
        ] {
            backend.actuate(&Primitive::Create {
                family,
                container: FakeBackend::DEFAULT_ROOT,
                flags: None,
                shape: None,
            });
        }
        let verbs = backend.carrier().verbs();
        assert_eq!(
            CreateDpio::decode_operands(&verbs[0]),
            Some(CreateDpio(DpioCreate {
                channel_mode: DpioChannelMode::LocalChannel,
                num_priorities: 8,
            }))
        );
        let Some(CreateDpsw(dpsw)) = CreateDpsw::decode_operands(&verbs[1]) else {
            panic!("a dpsw create");
        };
        assert_eq!(
            (dpsw.num_ifs, dpsw.flooding, dpsw.broadcast),
            (2, DpswFlooding::PerFdb, DpswBroadcast::PerFdb)
        );
        let Some(CreateDpseci(dpseci)) = CreateDpseci::decode_operands(&verbs[2]) else {
            panic!("a dpseci create");
        };
        assert_eq!(
            (
                dpseci.num_tx_queues,
                dpseci.num_rx_queues,
                &dpseci.priorities[..2]
            ),
            (2, 2, &[2, 4][..])
        );
        assert_eq!(
            CreateDpcon::decode_operands(&verbs[3]),
            Some(CreateDpcon(2))
        );
        let Some(CreateDpdmux(dpdmux)) = CreateDpdmux::decode_operands(&verbs[4]) else {
            panic!("a dpdmux create");
        };
        assert_eq!((dpdmux.method, dpdmux.num_ifs), (DpdmuxMethod::CVlanMac, 1));
    }

    // A dpmac create carries exactly `--mac-id=<id>` in the portal's dprc session; any
    // other flags, and the flag-less create, refuse typed before any frame
    // (`restool/dpmac_commands.c`:79-110).
    #[test]
    fn a_dpmac_create_sends_its_mac_id_and_refuses_anything_else() {
        let backend = echo_portal(vec![]);
        let create = |flags: Option<&[&str]>| Primitive::Create {
            family: Family::Dpmac,
            container: FakeBackend::DEFAULT_ROOT,
            flags: flags.map(|f| {
                dpaa2_api::contract::RestoolCreateFlags::new(
                    f.iter().map(|s| (*s).to_owned()).collect(),
                )
            }),
            shape: None,
        };
        let a = backend.actuate(&create(Some(&["--mac-id=5"])));
        assert_eq!(
            a.outcome.unwrap().unwrap(),
            Applied::Created(ObjectRef::new(Family::Dpmac, CREATED))
        );
        let sent = backend.carrier().sent.clone();
        assert_eq!(sent.len(), 3, "open, create, close");
        assert_eq!(sent[0].command_id(), Dprc::OPEN);
        assert_eq!(&sent[1].bytes()[6..9], &[0xc1, 0x90, 0x05]);
        assert_eq!(sent[2].command_id(), CommandId::v1(0x800));
        for flags in [
            &["--mac-id=5", "--container=dprc.1"][..],
            &["--num-queues=2"][..],
            &["--mac-id=banana"][..],
        ] {
            let a = backend.actuate(&create(Some(flags)));
            assert!(
                matches!(&a.outcome, Ok(Err(Error::Config(m))) if m.contains(flags[flags.len() - 1])),
                "{flags:?}: {:?}",
                a.outcome
            );
        }
        let a = backend.actuate(&create(None));
        assert!(
            matches!(
                a.outcome,
                Ok(Err(Error::NotCarried {
                    method: "wire create"
                }))
            ),
            "{:?}",
            a.outcome
        );
        assert_eq!(backend.carrier().sent.len(), 3, "no refusal sends a frame");
    }

    // A dpmac destroy finds the parent, then sends the destroy on its dprc; a dpmac a
    // driver holds refuses client-side before any destroy frame.
    #[test]
    fn a_dpmac_destroy_rides_the_parent_and_the_driver_guard() {
        let backend = echo_portal(vec![("dpmac", 17)]);
        let a = backend.actuate(&Primitive::Destroy {
            object: ObjectRef::new(Family::Dpmac, 17),
        });
        assert!(
            matches!(a.outcome, Ok(Ok(Applied::Done))),
            "{:?}",
            a.outcome
        );
        let verbs = backend.carrier().verbs();
        assert_eq!(verbs.len(), 1);
        assert_eq!(&verbs[0].bytes()[6..9], &[0xc1, 0x98, 0x11]);

        let root = std::env::temp_dir().join("dpaa2-mc-dpmac-bound-test");
        let _ = std::fs::remove_dir_all(&root);
        let dev = root.join("dprc.1/dpmac.17");
        std::fs::create_dir_all(&dev).unwrap();
        let driver = root.join("drivers/fsl_dpaa2_mac");
        std::fs::create_dir_all(&driver).unwrap();
        std::os::unix::fs::symlink(&driver, dev.join("driver")).unwrap();
        let bound = PortalMc::new(
            EchoMc::new(vec![("dpmac", 17)]),
            HELD,
            1,
            FslMcSysfs::new("dprc.1").with_devices_root(&root),
            Provenance::ObservedFake,
        );
        let a = bound.actuate(&Primitive::Destroy {
            object: ObjectRef::new(Family::Dpmac, 17),
        });
        assert!(
            matches!(&a.outcome, Ok(Err(Error::RestoolGuard { detail })) if detail.contains("fsl_dpaa2_mac")),
            "{:?}",
            a.outcome
        );
        assert_eq!(
            bound.carrier().sent.len(),
            0,
            "the guard runs before the walk"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    /// A kernel-bindable two-port dpsw block with `options` and `component_type`.
    fn dpsw_cfg(
        options: &[dpaa2_api::families::dpsw::DpswOpt],
        component_type: ComponentType,
    ) -> DpswCfg {
        use dpaa2_api::families::dpsw::{
            DpswCreate as Block, FdbAgingTime, MaxFdbEntries, MaxFdbMcGroups, MaxFdbs, MaxVlans,
            NumIfs,
        };
        let ok = "in envelope";
        DpswCfg::new(Block {
            num_ifs: NumIfs::new(2).expect(ok),
            options: options.iter().copied().collect(),
            max_vlans: MaxVlans::new(16).expect(ok),
            max_fdbs: MaxFdbs::new(2).expect(ok),
            max_fdb_entries: MaxFdbEntries::new(1024).expect(ok),
            fdb_aging_time: FdbAgingTime::new(300).expect(ok),
            max_fdb_mc_groups: MaxFdbMcGroups::new(32).expect(ok),
            mem_size: 0,
            component_type,
            flooding_cfg: FloodingCfg::PerFdb,
            broadcast_cfg: BroadcastCfg::PerFdb,
            max_meters_per_if: 0,
        })
        .expect("bindable")
    }

    // A dpsw shape sends its typed block in the hal's create, options and component type
    // included (bead dpaa2-controlplane-lah.27.5 retires ruling R5's refusals).
    #[test]
    fn a_dpsw_shape_sends_its_block_with_options_and_component_type() {
        use dpaa2_api::families::dpsw::DpswOpt;
        let backend = echo_portal(vec![]);
        let a = backend.actuate(&Primitive::Create {
            family: Family::Dpsw,
            container: FakeBackend::DEFAULT_ROOT,
            flags: None,
            shape: Some(CreateShape::Dpsw(dpsw_cfg(
                &[DpswOpt::BpPerIf, DpswOpt::LagDis],
                ComponentType::SVlan,
            ))),
        });
        assert_eq!(
            a.outcome.unwrap().unwrap(),
            Applied::Created(ObjectRef::new(Family::Dpsw, CREATED))
        );
        let verbs = backend.carrier().verbs();
        assert_eq!(
            CreateDpsw::decode_operands(&verbs[0]),
            Some(CreateDpsw(DpswCreate {
                num_ifs: 2,
                max_fdbs: 2,
                component_type: 1,
                flooding: DpswFlooding::PerFdb,
                broadcast: DpswBroadcast::PerFdb,
                max_vlans: 16,
                max_fdb_entries: 1024,
                fdb_aging_time: 300,
                max_fdb_mc_groups: 32,
                options: 0x180,
            }))
        );
        let params: Vec<u8> = (0..24).map(|at| verbs[0].param_u8(at)).collect();
        assert_eq!(params[4], 0x01);
        assert_eq!(params[16..], [0x80, 0x01, 0, 0, 0, 0, 0, 0]);
    }

    // A far end reads as restool prints and parses it: none is disconnected with link n/a;
    // a plain peer on interface 0 is named; a switch or demux peer, or another peer off
    // interface 0, cannot be named; an out-of-range state leaves the link unread
    // (`restool/dpdmux_commands.c`:342-366).
    #[test]
    fn a_far_end_reads_as_restool_prints_it() {
        let link = |ty: &str, id, interface, state| {
            let mut ep2_type = [0u8; 16];
            ep2_type[..ty.len()].copy_from_slice(ty.as_bytes());
            port_face(&dpaa2_hal::families::dprc::DprcConnection {
                ep2_id: id,
                ep2_interface_id: interface,
                ep2_type,
                state,
            })
        };
        let face = |face, link| PortFace { face, link };
        assert_eq!(
            link("", 0, 0, -1),
            face(DpswIfFace::Disconnected, Some(IfLinkState::NotApplicable))
        );
        assert_eq!(
            link("dpmac", 4, 0, 1),
            face(
                DpswIfFace::Connected(ObjectRef::new(Family::Dpmac, 4)),
                Some(IfLinkState::Up)
            )
        );
        assert_eq!(
            link("dpsw", 0, 1, 0),
            face(DpswIfFace::Unobservable, Some(IfLinkState::Down))
        );
        assert_eq!(
            link("dpni", 2, 1, 1),
            face(DpswIfFace::Unobservable, Some(IfLinkState::Up))
        );
        assert_eq!(
            link("dpni", 2, 0, 7),
            face(DpswIfFace::Connected(ObjectRef::new(Family::Dpni, 2)), None)
        );
    }

    // A dpseci shape sends its queue count as both counts, its options mask, and its
    // priorities split across the two slot arrays (bead dpaa2-controlplane-x4h).
    #[test]
    fn a_dpseci_shape_sends_its_block_with_options_and_priorities2() {
        use dpaa2_api::families::dpseci::{DpseciOpt, OptionMask};
        let backend = echo_portal(vec![]);
        let create = |cfg| Primitive::Create {
            family: Family::Dpseci,
            container: FakeBackend::DEFAULT_ROOT,
            flags: None,
            shape: Some(CreateShape::Dpseci(cfg)),
        };
        let cfg = |options, priorities: Vec<u8>| {
            DpseciCfg::new(options, priorities.len(), priorities).expect("envelope")
        };
        let all: Vec<u8> = (0..16).map(|at| at % 8 + 1).collect();
        for cfg in [
            cfg(OptionMask::empty(), vec![2; 3]),
            cfg(OptionMask::empty().with_flag(DpseciOpt::HasCg), all),
        ] {
            let a = backend.actuate(&create(cfg));
            assert_eq!(
                a.outcome.unwrap().unwrap(),
                Applied::Created(ObjectRef::new(Family::Dpseci, CREATED))
            );
        }
        let verbs = backend.carrier().verbs();
        assert_eq!(
            CreateDpseci::decode_operands(&verbs[0]),
            Some(CreateDpseci(DpseciCreate {
                priorities: [2, 2, 2, 0, 0, 0, 0, 0],
                num_tx_queues: 3,
                num_rx_queues: 3,
                options: 0,
                priorities2: [0; 8],
            }))
        );
        // `DPSECI_OPT_HAS_CG` is 0x20 (`fsl_dpseci.h`).
        assert_eq!(
            CreateDpseci::decode_operands(&verbs[1]),
            Some(CreateDpseci(DpseciCreate {
                priorities: [1, 2, 3, 4, 5, 6, 7, 8],
                num_tx_queues: 16,
                num_rx_queues: 16,
                options: 0x20,
                priorities2: [1, 2, 3, 4, 5, 6, 7, 8],
            }))
        );
    }

    // A dpcon shape sends its priority count whole, a non-default count included (ruling
    // R-3.6-2 on bead dpaa2-controlplane-teb.12).
    #[test]
    fn a_dpcon_shape_sends_its_priority_count() {
        let backend = echo_portal(vec![]);
        let a = backend.actuate(&Primitive::Create {
            family: Family::Dpcon,
            container: FakeBackend::DEFAULT_ROOT,
            flags: None,
            shape: Some(CreateShape::Dpcon(Priorities::new(5).expect("in range"))),
        });
        assert_eq!(
            a.outcome.unwrap().unwrap(),
            Applied::Created(ObjectRef::new(Family::Dpcon, CREATED))
        );
        let verbs = backend.carrier().verbs();
        assert_eq!(
            CreateDpcon::decode_operands(&verbs[0]),
            Some(CreateDpcon(5))
        );
    }

    // A dpio shape sends its channel mode and priority count whole, a non-default pair included
    // (`docs/baseline/dpio.md` "Option inventory").
    #[test]
    fn a_dpio_shape_sends_its_channel_mode_and_priority_count() {
        let backend = echo_portal(vec![]);
        let a = backend.actuate(&Primitive::Create {
            family: Family::Dpio,
            container: FakeBackend::DEFAULT_ROOT,
            flags: None,
            shape: Some(CreateShape::Dpio(DpioCfg {
                mode: ChannelMode::NoChannel,
                priorities: Priorities::new(3).expect("in range"),
            })),
        });
        assert_eq!(
            a.outcome.unwrap().unwrap(),
            Applied::Created(ObjectRef::new(Family::Dpio, CREATED))
        );
        let verbs = backend.carrier().verbs();
        assert_eq!(
            CreateDpio::decode_operands(&verbs[0]),
            Some(CreateDpio(DpioCreate {
                channel_mode: DpioChannelMode::NoChannel,
                num_priorities: 3,
            }))
        );
    }

    // A dpdmux shape sends restool's operands, the default interface included; one past
    // 16 bits refuses typed before any frame (bead dpaa2-controlplane-lah.27.12).
    #[test]
    fn a_dpdmux_shape_sends_its_block_with_the_default_if() {
        use dpaa2_api::families::dpdmux::KERNEL_CFG;
        let backend = echo_portal(vec![]);
        let create = |cfg| Primitive::Create {
            family: Family::Dpdmux,
            container: FakeBackend::DEFAULT_ROOT,
            flags: None,
            shape: Some(CreateShape::Dpdmux(cfg)),
        };
        let custom = DpdmuxCfg {
            method: Method::Custom,
            sends_custom_key_size: true,
            default_if: 1,
            ..KERNEL_CFG
        };
        for cfg in [KERNEL_CFG, custom] {
            let a = backend.actuate(&create(cfg));
            assert_eq!(
                a.outcome.unwrap().unwrap(),
                Applied::Created(ObjectRef::new(Family::Dpdmux, CREATED))
            );
        }
        let verbs = backend.carrier().verbs();
        let expect = |method, default_if| {
            Some(CreateDpdmux(DpdmuxCreate {
                method,
                num_ifs: 1,
                default_if,
                max_dmat_entries: 64,
                max_mc_groups: 32,
                options: 0x2,
            }))
        };
        assert_eq!(
            CreateDpdmux::decode_operands(&verbs[0]),
            expect(DpdmuxMethod::Mac, 0)
        );
        assert_eq!(
            CreateDpdmux::decode_operands(&verbs[1]),
            expect(DpdmuxMethod::Custom, 1)
        );
        assert_eq!(verbs[1].param_u16(4), 1);
        drop(verbs);
        let sent = backend.carrier().sent.len();
        let a = backend.actuate(&create(DpdmuxCfg {
            default_if: 1 << 16,
            ..KERNEL_CFG
        }));
        assert!(
            matches!(a.outcome, Ok(Err(Error::Config(_)))),
            "{:?}",
            a.outcome
        );
        assert_eq!(backend.carrier().sent.len(), sent);
    }

    // A dpni shape sends its typed block in the hal's create, an unsized queue count
    // resolved from the portal's own default, the filter, opr, and key operands included;
    // a shape beside restool flags refuses typed before any frame (rulings R2, R5, R6 on
    // bead dpaa2-controlplane-teb.8; bead dpaa2-controlplane-795).
    #[test]
    fn a_dpni_shape_sends_its_block_and_refuses_beside_flags() {
        let backend = echo_portal(vec![]).with_queues(3);
        let create = |cfg: DpniCfg, flags| Primitive::Create {
            family: Family::Dpni,
            container: FakeBackend::DEFAULT_ROOT,
            flags,
            shape: Some(CreateShape::Dpni(cfg)),
        };
        let pmd = dpaa2_api::families::dpni::Profile::Pmd.cfg();
        for cfg in [DpniCfg::defaults(), pmd] {
            let a = backend.actuate(&create(cfg, None));
            assert_eq!(
                a.outcome.unwrap().unwrap(),
                Applied::Created(ObjectRef::new(Family::Dpni, CREATED))
            );
        }
        let verbs = backend.carrier().verbs();
        let block = |at: usize| match CreateDpni::decode_operands(&verbs[at]) {
            Some(CreateDpni(block)) => block,
            None => panic!("a dpni create"),
        };
        assert_eq!((block(0).num_queues, block(0).num_tcs), (3, 0));
        assert_eq!(
            (block(1).num_queues, block(1).num_tcs, block(1).num_cgs),
            (16, 16, 24)
        );
        drop(verbs);

        let ok = "in envelope";
        let a = backend.actuate(&create(
            DpniCfg {
                mac_filter_entries: dpaa2_api::families::dpni::MacFilterEntries::new(16).expect(ok),
                dist_key_size: dpaa2_api::families::dpni::DistKeySize::new(8).expect(ok),
                num_opr: dpaa2_api::families::dpni::NumOpr::new(1).expect(ok),
                ..DpniCfg::defaults()
            },
            None,
        ));
        assert_eq!(
            a.outcome.unwrap().unwrap(),
            Applied::Created(ObjectRef::new(Family::Dpni, CREATED))
        );
        let verbs = backend.carrier().verbs();
        let Some(CreateDpni(carried)) = CreateDpni::decode_operands(&verbs[2]) else {
            panic!("a dpni create");
        };
        assert_eq!(
            (
                carried.mac_filter_entries,
                carried.dist_key_size,
                carried.num_opr
            ),
            (16, 8, 1)
        );
        drop(verbs);

        let sent = backend.carrier().sent.len();
        let flags = Some(dpaa2_api::contract::RestoolCreateFlags::new(vec![
            "--x".to_owned(),
        ]));
        let a = backend.actuate(&create(DpniCfg::defaults(), flags));
        assert!(
            matches!(a.outcome, Ok(Err(Error::Config(_)))),
            "{:?}",
            a.outcome
        );
        assert_eq!(backend.carrier().sent.len(), sent);
    }

    // Plug, move, connect, disconnect, and MAC ride their hal verbs on the right token
    // with the right operands; a switch endpoint keeps its interface.
    #[test]
    fn the_portal_carries_the_topology_primitives() {
        let backend = echo_portal(vec![]);
        let child = DprcId::new(2);
        let dpni = ObjectRef::new(Family::Dpni, 5);
        let steps = [
            Primitive::SetPlugged {
                container: child,
                object: dpni,
                plugged: true,
            },
            Primitive::Assign {
                parent: FakeBackend::DEFAULT_ROOT,
                object: dpni,
                child,
            },
            Primitive::Unassign {
                parent: FakeBackend::DEFAULT_ROOT,
                object: dpni,
                child,
            },
            Primitive::Connect {
                ancestor: FakeBackend::DEFAULT_ROOT,
                a: api_endpoint(Family::Dpsw, 0, Some(1)),
                b: api_endpoint(Family::Dpmac, 4, None),
            },
            Primitive::Disconnect {
                ancestor: FakeBackend::DEFAULT_ROOT,
                endpoint: api_endpoint(Family::Dpni, 5, None),
            },
            Primitive::SetMac {
                dpni: DpniId::new(5),
                mac: MacAddr::new([2, 0, 0, 0, 0, 1]),
            },
            Primitive::SetLabel {
                container: child,
                object: ObjectRef::new(Family::Dpio, 3),
                label: ConstructName::from("vpp"),
            },
        ];
        for step in &steps {
            let a = backend.actuate(step);
            assert!(
                matches!(a.outcome, Ok(Ok(Applied::Done))),
                "{step:?}: {:?}",
                a.outcome
            );
        }
        let verbs = backend.carrier().verbs();
        assert_eq!(
            Assign::decode_operands(&verbs[0]),
            Some(Assign(2, ObjectType::Dpni, 5, true))
        );
        assert_eq!(
            Assign::decode_operands(&verbs[1]),
            Some(Assign(2, ObjectType::Dpni, 5, false))
        );
        assert_eq!(
            Unassign::decode_operands(&verbs[2]),
            Some(Unassign(2, ObjectType::Dpni, 5))
        );
        let end = |object, id, interface| Endpoint {
            object,
            id,
            interface,
        };
        assert_eq!(
            Connect::decode_operands(&verbs[3]),
            Some(Connect(
                end(ObjectType::Dpsw, 0, 1),
                end(ObjectType::Dpmac, 4, 0)
            ))
        );
        assert_eq!(
            Disconnect::decode_operands(&verbs[4]),
            Some(Disconnect(end(ObjectType::Dpni, 5, 0)))
        );
        // The MAC write reads the attributes first for restool's NO_MAC_FILTER guard.
        assert_eq!(verbs[5].command_id(), GetAttributes::ID);
        assert_eq!(
            SetPrimaryMac::decode_operands(&verbs[6]),
            Some(SetPrimaryMac([2, 0, 0, 0, 0, 1]))
        );
        assert_eq!(
            SetObjLabel::decode_operands(&verbs[7]),
            Some(SetObjLabel(
                ObjectType::Dpio,
                3,
                "vpp".parse::<Label>().unwrap()
            ))
        );
    }

    // An oversize label refuses as a config error before any frame, as `create_dpni` does.
    #[test]
    fn an_oversize_label_refuses_before_any_frame() {
        let backend = echo_portal(vec![]);
        let a = backend.actuate(&Primitive::SetLabel {
            container: FakeBackend::DEFAULT_ROOT,
            object: ObjectRef::new(Family::Dpio, 3),
            label: ConstructName::from("sixteen-chars-xx"),
        });
        assert!(
            matches!(a.outcome, Ok(Err(Error::Config(_)))),
            "{:?}",
            a.outcome
        );
        assert_eq!(backend.carrier().sent.len(), 0);
    }

    // Steps outside the portal vocabulary keep the typed refusal, named per step
    // shape, and send nothing.
    #[test]
    #[allow(clippy::too_many_lines)] // one row per refused step shape
    fn uncarried_steps_refuse_typed_and_send_nothing() {
        let backend = echo_portal(vec![]);
        let mut steps: Vec<(Primitive, &str)> = Vec::new();
        for family in [
            Family::Dpdbg,
            Family::Dprtc,
            Family::Dpci,
            Family::Dpdmai,
            Family::Dpdcei,
            Family::Dpaiop,
            Family::Dpmac,
            Family::Dprc,
        ] {
            steps.push((
                Primitive::Create {
                    family,
                    container: FakeBackend::DEFAULT_ROOT,
                    flags: None,
                    shape: None,
                },
                "wire create",
            ));
        }
        let flags = || {
            Some(dpaa2_api::contract::RestoolCreateFlags::new(vec![
                "--x".to_owned(),
            ]))
        };
        steps.extend([
            (
                Primitive::CreateContainer {
                    parent: FakeBackend::DEFAULT_ROOT,
                    flags: flags(),
                },
                "create with restool create flags",
            ),
            (
                Primitive::Create {
                    family: Family::Dpni,
                    container: FakeBackend::DEFAULT_ROOT,
                    flags: flags(),
                    shape: None,
                },
                "create with restool create flags",
            ),
            (
                Primitive::Connect {
                    ancestor: FakeBackend::DEFAULT_ROOT,
                    // An interface past the hal endpoint's u16.
                    a: api_endpoint(Family::Dpci, 0, Some(u32::from(u16::MAX) + 1)),
                    b: api_endpoint(Family::Dpni, 5, None),
                },
                "wire connect",
            ),
        ]);
        for (step, name) in &steps {
            let a = backend.actuate(step);
            assert!(
                matches!(a.outcome, Ok(Err(Error::NotCarried { method })) if method == *name),
                "{step:?}: {:?}",
                a.outcome
            );
        }
        assert!(
            backend.carrier().sent.is_empty(),
            "no refused step reaches the carrier"
        );
    }

    #[test]
    fn the_rescan_rides_the_bus_write_and_sends_no_frame() {
        let root = std::env::temp_dir().join("dpaa2-mc-portal-rescan-test");
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let backend = PortalMc::new(
            EchoMc::new(vec![]),
            HELD,
            1,
            FslMcSysfs::new("dprc.1").with_bus_root(&root),
            Provenance::ObservedFake,
        );
        let a = backend.actuate(&Primitive::Rescan);
        assert!(
            matches!(a.outcome, Ok(Ok(Applied::Done))),
            "{:?}",
            a.outcome
        );
        assert_eq!(std::fs::read_to_string(root.join("rescan")).unwrap(), "1");
        assert!(backend.carrier().sent.is_empty(), "no frame");
        assert_eq!(backend.drain_captures(), [], "no capture");
        let _ = std::fs::remove_dir_all(&root);
    }

    // A flag-less container create sends restool's default options and an all-zero
    // label, and reads back the created id.
    #[test]
    fn a_flagless_container_create_sends_the_restool_default_mask() {
        const ID: [u8; 4] = CREATED.to_le_bytes();
        let mut backend = echo_portal(vec![]);
        backend.carrier.get_mut().inner.inner.canned = vec![(CreateContainer::ID, 8, &ID)];
        let created = backend.actuate(&Primitive::CreateContainer {
            parent: FakeBackend::DEFAULT_ROOT,
            flags: None,
        });
        assert!(
            matches!(created.outcome, Ok(Ok(Applied::Created(o))) if o == ObjectRef::new(Family::Dprc, CREATED)),
            "{:?}",
            created.outcome
        );
        let verbs = backend.carrier().verbs();
        assert_eq!(verbs.len(), 1);
        assert_eq!(
            CreateContainer::decode_operands(&verbs[0]),
            Some(CreateContainer(
                dprc_options_mask(dprc::Options::DEFAULT),
                None
            ))
        );
    }

    // A wire set-locked finds the container's parent and sends the verb there.
    #[test]
    fn a_wire_set_locked_rides_the_parent() {
        let backend = echo_portal(vec![("dprc", 2)]);
        let a = backend.actuate(&Primitive::SetLocked {
            container: DprcId::new(2),
            locked: true,
        });
        assert!(
            matches!(a.outcome, Ok(Ok(Applied::Done))),
            "{:?}",
            a.outcome
        );
        let verbs = backend.carrier().verbs();
        assert_eq!(verbs.len(), 1);
        assert_eq!(
            SetLocked::decode_operands(&verbs[0]),
            Some(SetLocked(2, true))
        );
    }

    // The wire move arms keep restool's plugged-state guard and send nothing
    // (`restool/dprc_commands.c`:1555-1587).
    #[test]
    fn wire_moves_refuse_a_plugged_object() {
        let object = ObjectRef::new(Family::Dpbp, 3);
        for step in [
            Primitive::Assign {
                parent: FakeBackend::DEFAULT_ROOT,
                object,
                child: DprcId::new(2),
            },
            Primitive::Unassign {
                parent: FakeBackend::DEFAULT_ROOT,
                object,
                child: DprcId::new(2),
            },
        ] {
            let mut backend = echo_portal(vec![("dpbp", 3)]);
            backend.carrier.get_mut().inner.inner.canned = vec![(GetObj::ID, 12, &[2, 0, 0, 0])];
            let a = backend.actuate(&step);
            assert!(
                matches!(&a.outcome, Ok(Err(Error::RestoolGuard { detail }))
                    if detail.contains("cannot be moved because it is currently in plugged state")),
                "{step:?}: {:?}",
                a.outcome
            );
            assert_eq!(backend.carrier().verbs(), [], "{step:?}");
        }
    }

    // A firmware refusal stays the typed inner status; an absent object is restool's
    // existence guard, both decided before any verdict. Each leaves its neutral facts
    // as evidence, and the facts rebuild the typed refusal (mc-portal-backend design D16).
    #[test]
    fn portal_refusals_stay_typed() {
        let mut backend = echo_portal(vec![]);
        backend.carrier.get_mut().inner.inner.refuse = Some((CreateDpbp::ID, 0x8));
        let a = backend.actuate(&Primitive::Create {
            family: Family::Dpbp,
            container: FakeBackend::DEFAULT_ROOT,
            flags: None,
            shape: None,
        });
        assert!(
            matches!(a.outcome, Ok(Err(Error::McStatus { status: 0x8 }))),
            "{:?}",
            a.outcome
        );
        let [Evidence::Portal(facts)] = a.evidence.as_slice() else {
            panic!("{:?}", a.evidence);
        };
        assert_eq!(
            crate::equivalence::rebuild(facts),
            Some(PortalError::Refused(Refusal::Firmware(
                dpaa2_hal::McStatus::NoResource
            )))
        );

        let a = backend.actuate(&Primitive::Destroy {
            object: ObjectRef::new(Family::Dpbp, 9),
        });
        assert!(
            matches!(&a.outcome, Ok(Err(Error::RestoolGuard { detail })) if detail == "dpbp.9 does not exist"),
            "{:?}",
            a.outcome
        );
        assert!(
            matches!(a.evidence.as_slice(), [Evidence::Portal(f)] if f.guard.as_deref() == Some("dpbp.9 does not exist")),
            "{:?}",
            a.evidence
        );
    }
}
