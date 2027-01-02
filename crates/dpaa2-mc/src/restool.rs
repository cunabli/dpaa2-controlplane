//! The [`RestoolMc`] shim: the phase-1 [`McControl`] implementation.
//!
//! [`RestoolMc`] reproduces the exact `restool` v2.4 sequence from the design recipe
//! (`--script` create + plug-assign + connect + sync; observe via
//! `dprc show`/`dpni info`/`dpmac info`) behind the neutral trait, so a future ioctl
//! backend can replace it without touching the core. It introduces **no `unsafe`
//! code** and keeps the workspace `unsafe_code = "forbid"` lint intact (mc-backend
//! spec). netdev observation and driver binding live in [`SysfsKernel`](crate::SysfsKernel).

use std::collections::{BTreeMap, BTreeSet};
use std::io;
use std::path::Path;

use dpaa2_api::contract::{
    DpdmuxDetail, DpdmuxIfDetail, DpseciDetail, DpseciPortalReadout, DpswDetail, DpswIfDetail,
    DpswIfFace, Evidence, McControl, McFirmwareVersion, RestoolInvocation, WireControl,
};
use dpaa2_api::core::error::Error;
use dpaa2_api::core::family::{ALL_FAMILIES, DERIVED_FAMILIES, Family};
use dpaa2_api::core::inventory::{Availability, Ceiling, DpmacOffer, Inventory};
use dpaa2_api::core::model::{
    DpmacId, DpniId, DprcId, Endpoint, ObjectRef, ObservedDpmac, ObservedDpni, ObservedTopology,
};
use dpaa2_api::core::types::ConstructName;
use dpaa2_api::families::dpdcei::DpdceiAttributes;
use dpaa2_api::families::dpdmai::DpdmaiAttributes;
use dpaa2_api::families::dpdmux::{
    DpdmuxCfg, DpdmuxOpt, Method, ObservedOpts as DpdmuxOpts, RawEscape as DpdmuxRawEscape,
};
use dpaa2_api::families::dpio::{ChannelMode, DpioCfg, Priorities};
use dpaa2_api::families::dpmac::{
    CounterRead, CounterReadout, CounterRow, DpmacObservation, EthIf,
};
use dpaa2_api::families::dpni::{
    DpniCfg, DpniObservation, DpniOpt, FsEntries, LinkState, MacFilterEntries, NumCeetmCh, NumCgs,
    NumOpr, NumQueues, NumTcs, OptionMask, QosEntries, RawEscape, VlanFilterEntries,
};
use dpaa2_api::families::dprc;
use dpaa2_api::families::dprtc::DprtcAttributes;
use dpaa2_api::families::dpseci::{self, DpseciCfg};
use dpaa2_api::families::dpsw::{
    BroadcastCfg, ComponentType, CounterReadout as DpswCounterReadout, DpswCfg, DpswCounterRead,
    DpswOpt, FdbAgingTime, FloodingCfg, IfLinkState, MaxFdbEntries, MaxFdbMcGroups, MaxFdbs,
    MaxVlans, NumIfs, ObservedOpts, RawEscape as DpswRawEscape, Taildrop,
};
use dpaa2_api::families::pool_lifecycle::{ObservedPoolObject, RawLabel};
use dpaa2_api::families::verbs::{self, LegacyDpbpCreate};
use dpaa2_api::intent::compiled::Container;
use dpaa2_api::plan::dprc as dprc_plan;
use dpaa2_hal::families::dpseci::GetAttributes as DpseciGetAttributes;
use dpaa2_hal::{
    ApiVersion, Dpseci, DpseciAttributes, Handle, McPortal, McStatus, TransportRefusal,
};
use dpaa2_trace::{Capture, CaptureSource};

use crate::parse;
use crate::parse::RawDpniAttr;
use crate::retry::{RetryPolicy, SharedBounds};
use crate::runner::{RestoolRunner, RunOutcome, Runner};

/// The default fsl-mc root container.
pub const DEFAULT_CONTAINER: &str = "dprc.1";

/// The substring that marks a restool client-side portal-open failure — the single-opener
/// collision [`RestoolMc::run_verb`](RestoolMc) retries (V-CONC-1 rev 1; bead
/// dpaa2-controlplane-f59). The board message is `open() failed : Invalid argument`; the
/// discriminant is the `open()` syscall name alone, so the EINVAL wording may drift.
const PORTAL_OPEN_FAILURE: &str = "open() failed";

/// The MC's own container, aliased `mc.global` by restool; only `dprc show` (and
/// its `--resources` variant) is accepted against it (`dprc.md` mc.global section).
const MC_GLOBAL: &str = "mc.global";

/// The ADR-0003 §3 port safety matrix, transcribed once — the single Rust copy the
/// southbound consults (task 3.5, design D2; ADR-0002). A reserved dpmac may never anchor a
/// port; the reason string is the one `REF_INVENTORY` records
/// (`models/intent/inventory.qnt`). Any dpmac not listed here is [`Availability::Free`]
/// unless a DPL object holds it (which this adapter cannot yet observe — see
/// [`RestoolMc::read_inventory`]).
fn reserved_reason(id: DpmacId) -> Option<&'static str> {
    match id.into_inner() {
        17 => Some("it carries dpni.0, the board's management interface"),
        _ => None,
    }
}

/// One dpmac's inventory offer from its parsed `dpmac info`, against the root rows'
/// labels; shared by both backends so the offer cannot drift between them.
pub(crate) fn dpmac_offer(
    id: DpmacId,
    raw: &parse::RawDpmacOffer,
    labels: &BTreeMap<(Family, u32), String>,
) -> Result<DpmacOffer, Error> {
    // DPMAC-I3: these attributes are immutable; a missing one is a parse
    // failure, not a default — an invented rate/media would misdescribe the
    // port to `compile`.
    let (Some(max_rate), Some(eth_if), Some(link_type)) = (raw.max_rate, raw.eth_if, raw.link_type)
    else {
        return Err(Error::Parse(format!(
            "dpmac info {id}: missing max_rate/eth_if/link_type"
        )));
    };
    // Availability precedence: (1) the ADR-0003 §3 safety matrix is strongest
    // — a reserved dpmac is Reserved even when it anchors a labelled dpni;
    // (2) else if it anchors a dpni, it reports that dpni's raw label as the
    // owner verbatim (empty included); the api side judges it — empty ⇒ the DPL
    // resident "dpl", a declared name ⇒ Free (ADR-0010 §4 refined by ADR-0015,
    // Inventory::availability_of); (3) else Free.
    let avail = if let Some(why) = reserved_reason(id) {
        Availability::Reserved(why.to_owned())
    } else if let Some(label) = raw
        .endpoint
        .and_then(|ep| labels.get(&(Family::Dpni, ep.into_inner())))
    {
        Availability::Foreign(label.clone())
    } else {
        Availability::Free
    };
    Ok(DpmacOffer {
        id,
        max_rate,
        eth_if,
        link_type,
        avail,
    })
}

/// ADR-0011's per-family ceiling policy, transcribed once (task 3.5). It is *not* a
/// plain "listed pool ⇒ [`Ceiling::Counted`]" rule: only dpbp's `bp` pool (decision 1)
/// and dpcon's `swpch.2wq` pool are true counts — dpcon's at one unit per create at the
/// engine's fixed two-priority operand (DPCON-I3), credited back symmetrically on destroy
/// (V-DPCON-2 rev 1; bead dpaa2-controlplane-qry). Each is the LIVE FREE count the listing
/// reports, a shrinking headroom, not a static cap (bead dpaa2-controlplane-b4c; the
/// V-CEIL-1 law), so
/// [`Ceiling::Counted`] carries free units the admission/grow paths read as headroom
/// directly, never compared to population. The listing drops a drained pool's row, so an
/// absent `bp`/`swpch.2wq` row in a non-empty listing decodes as `Counted(0)`; an empty
/// listing stays [`Ceiling::Unknown`] (ADR-0011 decision 1; V-ROLLBACK-1 rev 9). dpmcp's `mcp` pool is a per-boot budget the
/// listing reports but destroy never returns, so it is [`Ceiling::Observed`] (decision 3), a
/// static bracket; dpni's ceiling of 18 is measured but *unlisted* (decision 2); every other
/// derived family was never measured and stays [`Ceiling::Unknown`]. This never invents a
/// number — the two `Observed` values are the ones ADR-0011/`REF_INVENTORY` record.
#[must_use]
pub fn ceiling_of(family: Family, pools: &BTreeMap<String, i64>) -> Ceiling {
    let counted = |row: &str| match pools.get(row) {
        Some(&n) => Ceiling::Counted(n),
        None if pools.is_empty() => Ceiling::Unknown,
        None => Ceiling::Counted(0),
    };
    match family {
        Family::Dpbp => counted("bp"),
        Family::Dpcon => counted("swpch.2wq"),
        Family::Dpmcp => pools
            .get("mcp")
            .map_or(Ceiling::Unknown, |&n| Ceiling::Observed {
                n,
                provenance: "ADR-0011 decision 3 (V-CEIL-1 rev 2, 2026-08-29): MC portals are a \
                 fixed per-boot budget the listing reports, never returned by destroy"
                    .to_owned(),
            }),
        Family::Dpni => Ceiling::Observed {
            n: 18,
            provenance: "ADR-0011 decision 2 (V-CEIL-1, 2026-08-29): the 18th dpni is refused \
                 with every listed pool showing room; an unlisted resource"
                .to_owned(),
        },
        _ => Ceiling::Unknown,
    }
}

/// The wire bit of the named MC 10.39 flag `opt`, from `restool/mc_v10/fsl_dpni.h`
/// (lines ~75-142).
///
/// Adapter policy stays in the southbound, not on the domain surface (ADR-0018); the
/// wildcard-free match forces a new `DpniOpt` variant to state its bit before it compiles.
/// The four unnamed header flags (0x20/0x400/0x800/0x1000) have no variant by design.
#[must_use]
pub const fn dpni_opt_bit(opt: DpniOpt) -> u32 {
    match opt {
        DpniOpt::TxFrmRelease => 0x0001,
        DpniOpt::NoMacFilter => 0x0002,
        DpniOpt::HasPolicing => 0x0004,
        DpniOpt::SharedCongestion => 0x0008,
        DpniOpt::HasKeyMasking => 0x0010,
        DpniOpt::HasOpr => 0x0040,
        DpniOpt::OprPerTc => 0x0080,
        DpniOpt::SingleSender => 0x0100,
        DpniOpt::CustomCg => 0x0200,
        DpniOpt::StashingDis => 0x2000,
    }
}

/// Folds the typed option set into the one raw `u32` the shim emits (`--options=0x…`),
/// OR-ing each named flag's bit with every escape's raw value (`PFDR_IN_PEB`
/// `0x80000000`). The arithmetic is `u32` because the escape sets bit 31; restool parses
/// `--options` via `strtoull`, so hex text is accepted. The shim never emits an
/// option-name token — restool's token parsing is loose (dpni-typestate design Risks) —
/// so this computed mask is the single source.
pub(crate) fn dpni_options_mask(mask: &OptionMask) -> u32 {
    let mut raw = 0u32;
    for &flag in mask.flags() {
        raw |= dpni_opt_bit(flag);
    }
    for &escape in mask.escapes() {
        raw |= escape.raw_value();
    }
    raw
}

/// The inverse of [`dpni_options_mask`]: decodes a raw `dpni_attr.options` mask back into
/// the typed set. `0x80000000` maps to the `PFDR_IN_PEB` escape; every other set bit that
/// names no vocabulary flag makes this return `None` — an honest gap, because the typed
/// set cannot faithfully represent an unnamed bit (dpni-typestate design D2/D4). The four
/// unnamed header flags fall in that class by design.
fn decode_dpni_options(raw: u32) -> Option<OptionMask> {
    let mut mask = OptionMask::empty();
    let mut consumed = 0u32;
    for flag in DpniOpt::MC_VOCABULARY {
        let bit = dpni_opt_bit(flag);
        if raw & bit != 0 {
            mask = mask.with_flag(flag);
            consumed |= bit;
        }
    }
    if raw & RawEscape::PfdrInPeb.raw_value() != 0 {
        mask = mask.with_escape(RawEscape::PfdrInPeb);
        consumed |= RawEscape::PfdrInPeb.raw_value();
    }
    if raw & !consumed != 0 {
        return None;
    }
    Some(mask)
}

/// Maps a parsed `dpni_attr` block to the domain [`DpniObservation`]
/// (dpni-typestate task 4.1; dpni-typestate design D4). The asymmetric read-back is
/// mapped to domain names: `num_tx_tcs`
/// is the cfg-settable TC half that becomes `num_tcs` (the baseline's never-settable
/// `num_rx_tcs` law, `docs/baseline/dpni.md` "Never settable"), and `num_channels`
/// becomes `num_ceetm_ch`. Write-only `dist_key_size` has no read-back and is never
/// synthesized; the informational `num_rx_tcs` / `qos_key_size` / `fs_key_size` stay on
/// the raw struct and never enter the observation. Returns `None` on any missing or
/// out-of-envelope field, or an unnamed option bit — the honest gap.
fn map_dpni_observation(attr: &RawDpniAttr) -> Option<DpniObservation> {
    Some(DpniObservation {
        options: decode_dpni_options(attr.options)?,
        num_queues: NumQueues::new(attr.num_queues?).ok()?,
        num_tcs: NumTcs::new(attr.num_tx_tcs?).ok()?,
        mac_filter_entries: MacFilterEntries::new(attr.mac_entries?).ok()?,
        vlan_filter_entries: VlanFilterEntries::new(attr.vlan_entries?).ok()?,
        qos_entries: QosEntries::new(attr.qos_entries?).ok()?,
        fs_entries: FsEntries::new(attr.fs_entries?).ok()?,
        num_cgs: NumCgs::new(attr.num_cgs?).ok()?,
        num_ceetm_ch: NumCeetmCh::new(attr.num_channels?).ok()?,
        num_opr: NumOpr::new(attr.num_opr?).ok()?,
    })
}

/// The portal's [`map_dpni_observation`]: the typed `GET_ATTR` readback fills every field
/// `dpni info` prints, so the same honest-gap rules apply (mc-portal-backend design D19).
pub(crate) fn map_dpni_attributes(attr: &dpaa2_hal::DpniAttributes) -> Option<DpniObservation> {
    map_dpni_observation(&RawDpniAttr {
        options: attr.options,
        num_queues: Some(attr.num_queues.into()),
        num_cgs: Some(attr.num_cgs.into()),
        num_rx_tcs: Some(attr.num_rx_tcs.into()),
        num_tx_tcs: Some(attr.num_tx_tcs.into()),
        mac_entries: Some(attr.mac_filter_entries.into()),
        vlan_entries: Some(attr.vlan_filter_entries.into()),
        qos_entries: Some(attr.qos_entries.into()),
        fs_entries: Some(attr.fs_entries),
        qos_key_size: Some(attr.qos_key_size.into()),
        fs_key_size: Some(attr.fs_key_size.into()),
        num_channels: Some(attr.num_ceetm_ch.into()),
        num_opr: Some(attr.num_opr),
        wriop_version: Some(attr.wriop_version),
    })
}

/// Appends `flag=<v>` to `args` only when `v` is nonzero — 0 means "omit ⇒ MC default"
/// (DPNI-I7, `docs/baseline/dpni.md` "Option inventory": an omitted flag sends literal 0
/// and the MC applies its own default).
fn push_dpni_flag(args: &mut Vec<String>, flag: &str, v: u16) {
    if v != 0 {
        args.push(format!("{flag}={v}"));
    }
}

/// Builds the `restool --script dpni create …` argument vector from the typed create
/// block (dpni-typestate task 4.1). `--num-queues` always rides with the effective count
/// (`queues`, host-derived when the block is unsized); every other sizing field is
/// emitted only when nonzero (DPNI-I7). The flag spellings are verified against restool's
/// create parser (`restool/dpni_commands.c` lines 202-287): the new `--mac-filter-entries`
/// / `--vlan-filter-entries` spellings, and `--num-channels` for `num_ceetm_ch`. Options
/// are one computed raw mask (`--options=0x…`), emitted only when nonzero, never a name
/// token (dpni-typestate design Risks).
fn dpni_create_args(cfg: &DpniCfg, queues: usize) -> Vec<String> {
    let mut args = vec![
        "--script".to_owned(),
        "dpni".to_owned(),
        "create".to_owned(),
        format!("--num-queues={queues}"),
    ];
    push_dpni_flag(&mut args, "--num-tcs", cfg.num_tcs.get());
    push_dpni_flag(
        &mut args,
        "--mac-filter-entries",
        cfg.mac_filter_entries.get(),
    );
    push_dpni_flag(
        &mut args,
        "--vlan-filter-entries",
        cfg.vlan_filter_entries.get(),
    );
    push_dpni_flag(&mut args, "--qos-entries", cfg.qos_entries.get());
    push_dpni_flag(&mut args, "--fs-entries", cfg.fs_entries.get());
    push_dpni_flag(&mut args, "--num-cgs", cfg.num_cgs.get());
    push_dpni_flag(&mut args, "--dist-key-size", cfg.dist_key_size.get());
    push_dpni_flag(&mut args, "--num-channels", cfg.num_ceetm_ch.get());
    push_dpni_flag(&mut args, "--num-opr", cfg.num_opr.get());
    let mask = dpni_options_mask(&cfg.options);
    if mask != 0 {
        args.push(format!("--options=0x{mask:x}"));
    }
    args
}

// ---- dpseci create/read paths (dpseci-typestate task 3.2; bead dpaa2-controlplane-lbk.7) ----

/// Each named dpseci option flag's wire bit, from `restool/mc_v10/fsl_dpseci.h`
/// (`DPSECI_OPT_HAS_CG` 0x20 :54, `DPSECI_OPT_HAS_OPR` 0x40 :59, `DPSECI_OPT_OPR_SHARED`
/// 0x80 :64). Adapter policy stays in the southbound, not on the domain surface (ADR-0018);
/// the wildcard-free match forces a new `DpseciOpt` variant to state its bit before it
/// compiles. This is the single spelling of the bits, shared by the create render
/// (`dpseci_options_mask`) and the `GET_ATTR` decode (`decode_dpseci_options`).
#[must_use]
pub const fn dpseci_opt_bit(opt: dpseci::DpseciOpt) -> u32 {
    match opt {
        dpseci::DpseciOpt::HasCg => 0x20,
        dpseci::DpseciOpt::HasOpr => 0x40,
        dpseci::DpseciOpt::OprShared => 0x80,
    }
}

/// Folds the typed option set into the one raw `u32` the shim emits (`--options=0x…`),
/// OR-ing each named flag's bit with every escape's raw value — the [`dpni_options_mask`]
/// idiom. restool parses `--options` via `strtoull`, so hex text is accepted, and this
/// computed mask is the single source (the shim never emits an option-name token).
pub(crate) fn dpseci_options_mask(mask: &dpseci::OptionMask) -> u32 {
    let mut raw = 0u32;
    for &flag in mask.flags() {
        raw |= dpseci_opt_bit(flag);
    }
    for &escape in mask.escapes() {
        raw |= escape.raw_value();
    }
    raw
}

/// The inverse of [`dpseci_options_mask`]: decodes a raw `GET_ATTR` options mask into the
/// typed set, the [`decode_dpni_options`] idiom. Named vocabulary bits become flags; each
/// remaining set bit is attributed per-bit as a [`RawEscape`](dpseci::RawEscape) carrying its
/// value, so an unnamed firmware bit is attributed, never silently merged into the named flags
/// and never erased (dpseci-typestate design D4; dpseci-hardening design D1). The per-bit
/// escapes round-trip exactly through [`dpseci_options_mask`], matching the model's single-bit
/// `RawBits` shape, so the decode is total — there is no gap.
pub(crate) fn decode_dpseci_options(raw: u32) -> dpseci::OptionMask {
    let mut mask = dpseci::OptionMask::empty();
    let mut consumed = 0u32;
    for flag in dpseci::DpseciOpt::MC_VOCABULARY {
        let bit = dpseci_opt_bit(flag);
        if raw & bit != 0 {
            mask = mask.with_flag(flag);
            consumed |= bit;
        }
    }
    let unnamed = raw & !consumed;
    for bit_pos in 0..u32::BITS {
        let bit = 1u32 << bit_pos;
        if unnamed & bit != 0 {
            mask = mask.with_escape(dpseci::RawEscape::new(bit));
        }
    }
    mask
}

/// Builds the `restool --script dpseci create …` argument vector from the typed create
/// block (dpseci-typestate task 3.2). `--num-queues` and `--priorities` are both mandatory
/// (`docs/baseline/dpseci.md` "Command surface": no defaults); `--priorities` is the CSV of
/// the per-queue values, whose count equals `--num-queues` by construction
/// ([`DpseciCfg::new`]). `--options` is one computed raw mask, emitted only when nonzero
/// (an empty mask sends no flag), never a name token — the [`dpni_create_args`] idiom. The
/// container arg rides last, as the dprc-script create recipe renders it.
pub(crate) fn dpseci_create_args(cfg: &DpseciCfg, container: &str) -> Vec<String> {
    let priorities = cfg
        .priorities()
        .iter()
        .map(u8::to_string)
        .collect::<Vec<_>>()
        .join(",");
    let mut args = vec![
        "--script".to_owned(),
        "dpseci".to_owned(),
        "create".to_owned(),
        format!("--num-queues={}", cfg.num_queues()),
        format!("--priorities={priorities}"),
    ];
    let mask = dpseci_options_mask(cfg.options());
    if mask != 0 {
        args.push(format!("--options=0x{mask:x}"));
    }
    args.push(format!("--container={container}"));
    args
}

/// A dpseci `GET_ATTR` read-back, or the typed this-run unobservable outcome.
///
/// The read rides the `/dev/dprc.N` MC-portal primitive (`dpaa2_hal::core::portal`, ADR-0021).
/// When the portal is unavailable — device node missing, or permission denied on an
/// unprivileged run — the result is [`Unobservable`](Self::Unobservable), never an error:
/// convergence reads it as absence of evidence, never as drift
/// (dpseci-typestate design D5). An MC refusal on an *open* portal, by contrast, is a real
/// [`Error`] worth surfacing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DpseciReadout {
    /// `GET_ATTR` completed: the object's attributes.
    Observed(DpseciObservation),
    /// The portal was unavailable this run; the reason is carried for display only.
    Unobservable {
        /// Why the read could not run (device missing / permission denied).
        reason: String,
    },
}

/// The attributes a dpseci `GET_ATTR` witnesses (`dpaa2_hal::DpseciAttributes` mapped into the
/// domain vocabulary). This is the only observable for the options mask — restool `info`
/// discards it (DPSECI-I3, dpseci-typestate design D5), so the reconciler judges `HAS_CG`
/// drift from [`options`](Self::options) here and never from the `info` parse.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DpseciObservation {
    /// The dpseci object id `GET_ATTR` echoed.
    pub id: u32,
    /// Queues towards the SEC.
    pub num_tx_queues: u8,
    /// Queues back from the SEC.
    pub num_rx_queues: u8,
    /// The options mask decoded into the typed vocabulary — named flags plus any unnamed bit
    /// attributed per-bit as a raw escape (`decode_dpseci_options`; dpseci-hardening design D1).
    pub options: dpseci::OptionMask,
    /// The dpseci API major version `GET_API_VERSION` echoed, read in the same portal session
    /// as the attributes (dpseci-typestate task 4.1; `GET_API_VERSION` is whitelist row 43).
    pub api_major: u16,
    /// The dpseci API minor version `GET_API_VERSION` echoed.
    pub api_minor: u16,
}

/// Maps hal's decoded `GET_ATTR` and `GET_API_VERSION` payloads into the one domain
/// observation (ADR-0018: policy maps, hal stays untyped). Both ride one portal session, so
/// the version folds in beside the attributes here. The raw options mask is decoded in the shim.
fn map_dpseci_attributes(attr: DpseciAttributes, version: ApiVersion) -> DpseciObservation {
    DpseciObservation {
        id: attr.id,
        num_tx_queues: attr.num_tx_queues,
        num_rx_queues: attr.num_rx_queues,
        options: decode_dpseci_options(attr.options),
        api_major: version.major,
        api_minor: version.minor,
    }
}

/// Maps a portal `io::Error` into the shim vocabulary (ADR-0018). Unavailability — a
/// missing device node (`NotFound`) or a permission-denied open (`PermissionDenied`;
/// the ioctl whitelist `-EACCES` arrives typed via [`classify_portal_refusal`]) — is the typed [`DpseciReadout::Unobservable`], never an error
/// (dpseci-typestate design D5). Any other transport failure is a real [`Error::Backend`].
fn classify_portal_io(e: &io::Error, ctx: &str) -> Result<DpseciReadout, Error> {
    match e.kind() {
        io::ErrorKind::NotFound | io::ErrorKind::PermissionDenied => {
            // The system's words, without the errno suffix.
            let system = e.to_string();
            let system = system.split(" (os error").next().unwrap_or_default();
            Ok(DpseciReadout::Unobservable {
                reason: format!("{ctx} failed: {system}"),
            })
        }
        _ => Err(Error::Backend(format!("dpseci MC-portal {ctx}: {e}"))),
    }
}

/// Maps a typed ioctl [`TransportRefusal`] the same way (ADR-0004 §6): the whitelist
/// `-EACCES` is [`DpseciReadout::Unobservable`] (dpseci-typestate design D5), a
/// [`TransportRefusal::Io`] goes through [`classify_portal_io`], and busy or timeout is a
/// real [`Error::Backend`].
fn classify_portal_refusal(refusal: TransportRefusal, ctx: &str) -> Result<DpseciReadout, Error> {
    match refusal {
        TransportRefusal::Io(e) => classify_portal_io(&e, ctx),
        // The kernel answers a command it does not allow with EACCES.
        TransportRefusal::WhitelistDenied => Ok(DpseciReadout::Unobservable {
            reason: format!("{ctx} failed: Permission denied"),
        }),
        TransportRefusal::Busy | TransportRefusal::TimedOut => {
            Err(Error::Backend(format!("dpseci MC-portal {ctx}: {refusal}")))
        }
    }
}

/// An MC non-OK status on an *open* portal: a real refusal worth surfacing, not
/// unobservability (dpseci-typestate design D5). It is the same typed [`Error::McStatus`]
/// the restool stderr parse yields (ADR-0004 §6, mc-portal-backend design D9).
fn portal_mc_refusal(status: McStatus) -> Error {
    Error::McStatus {
        status: status.code(),
    }
}

/// Runs Open → `GetAttributes` → `GetApiVersion` → Close against the MC portal at `path`
/// over hal's typed send seam (dpseci-typestate task 3.2; task 4.1 adds the version leg;
/// mc-portal-backend design D12; ADR-0018). Both reads ride one session — the status row
/// shows the options mask and the API version together or not at all — and the handle is
/// closed best-effort even when a read faults; a close the transport refuses leaves hal's
/// leak record (ADR-0021). Pulled out as a free function so the unobservable arm is
/// unit-testable against a nonexistent device path with no board.
pub(crate) fn read_dpseci_over_portal(
    path: impl AsRef<Path>,
    dpseci_id: u32,
) -> Result<DpseciReadout, Error> {
    let path = path.as_ref();
    let mut portal = match McPortal::open(path) {
        Ok(p) => p,
        Err(e) => return classify_portal_io(&e, &format!("opening {}", path.display())),
    };
    let mut handle = match Handle::<Dpseci>::open(&mut portal, dpseci_id) {
        Ok(Ok(handle)) => handle,
        Ok(Err(s)) => return Err(portal_mc_refusal(s)),
        Err(refusal) => return classify_portal_refusal(refusal, "sending dpseci OPEN"),
    };
    let attr = handle.send(&mut portal, DpseciGetAttributes);
    let version = Dpseci::api_version(&mut portal);
    // Best-effort close: the token must be released whether or not the reads succeeded.
    let _ = handle.close(&mut portal);
    let attr = match attr {
        Ok(Ok(a)) => a,
        Ok(Err(s)) => return Err(portal_mc_refusal(s)),
        Err(refusal) => return classify_portal_refusal(refusal, "sending dpseci GET_ATTR"),
    };
    let version = match version {
        Ok(Ok(v)) => v,
        Ok(Err(s)) => return Err(portal_mc_refusal(s)),
        Err(refusal) => {
            return classify_portal_refusal(refusal, "sending dpseci GET_API_VERSION");
        }
    };
    Ok(DpseciReadout::Observed(map_dpseci_attributes(
        attr, version,
    )))
}

// ---- dpsw create render (dpsw-typestate task 4.1; bead dpaa2-controlplane-dbf.12) ----

/// Each named dpsw option flag's wire bit, from `restool/mc_v10/fsl_dpsw.h`
/// (`DPSW_OPT_FLOODING_DIS` 0x1 :51, `MULTICAST_DIS` 0x4 :54, `CTRL_IF_DIS` 0x10 :57,
/// `FLOODING_METERING_DIS` 0x20 :60, `METERING_EN` 0x40 :63, `BP_PER_IF` 0x80 :72,
/// `LAG_DIS` 0x100 :68). Adapter policy stays in the southbound (ADR-0018); the
/// wildcard-free match forces a new [`DpswOpt`] variant to state its bit before it compiles.
#[must_use]
pub const fn dpsw_opt_bit(opt: DpswOpt) -> u32 {
    match opt {
        DpswOpt::FloodingDis => 0x1,
        DpswOpt::MulticastDis => 0x4,
        DpswOpt::CtrlIfDis => 0x10,
        DpswOpt::FloodingMeteringDis => 0x20,
        DpswOpt::MeteringEn => 0x40,
        DpswOpt::BpPerIf => 0x80,
        DpswOpt::LagDis => 0x100,
    }
}

/// Folds the named option set into the one raw `u32` the shim emits (`--options=0x…`), the
/// [`dpseci_options_mask`] idiom. restool's `parse_generic_create_options` tries each token
/// against the flag names first, then falls back to `strtoull`-of-hex for an unmatched token
/// (`restool/restool.c:1598-1606`), so a computed hex mask is accepted verbatim — the form
/// dpseci create already renders, kept identical here.
pub(crate) fn dpsw_options_mask(opts: &BTreeSet<DpswOpt>) -> u32 {
    opts.iter()
        .fold(0u32, |raw, &flag| raw | dpsw_opt_bit(flag))
}

/// The restool `--component-type` value token for a [`ComponentType`]. restool's
/// `dpsw_parse_component_type` `strcmp`s the argument against the stringified enum name
/// (`restool/dpsw_commands.c:305-308`, `OPTION_MAP_ENTRY` = `{#_option, _option}`), so the
/// full `DPSW_COMPONENT_TYPE_*` token is what it parses — `docs/baseline/dpsw.md` "Option
/// inventory" abbreviates it to `C_VLAN`/`S_VLAN`. Adapter policy — the token spelling stays here.
const fn dpsw_component_type_arg(c: ComponentType) -> &'static str {
    match c {
        ComponentType::CVlan => "DPSW_COMPONENT_TYPE_C_VLAN",
        ComponentType::SVlan => "DPSW_COMPONENT_TYPE_S_VLAN",
    }
}

/// The restool `--flooding-cfg` value token for a [`FloodingCfg`]. restool `strcmp`s the full
/// stringified enum name (`restool/dpsw_commands.c:311-313`); the baseline abbreviates it to
/// `PER_VLAN`/`PER_FDB`. Adapter policy — the token spelling stays here (ADR-0018).
const fn dpsw_flooding_cfg_arg(f: FloodingCfg) -> &'static str {
    match f {
        FloodingCfg::PerVlan => "DPSW_FLOODING_PER_VLAN",
        FloodingCfg::PerFdb => "DPSW_FLOODING_PER_FDB",
    }
}

/// The restool `--broadcast-cfg` value token for a [`BroadcastCfg`]. restool `strcmp`s the full
/// stringified enum name (`restool/dpsw_commands.c:317-319`); the baseline abbreviates it to
/// `PER_OBJECT`/`PER_FDB`. Adapter policy — the token spelling stays here (ADR-0018).
const fn dpsw_broadcast_cfg_arg(b: BroadcastCfg) -> &'static str {
    match b {
        BroadcastCfg::PerObject => "DPSW_BROADCAST_PER_OBJECT",
        BroadcastCfg::PerFdb => "DPSW_BROADCAST_PER_FDB",
    }
}

/// Builds the `restool --script dpsw create …` argument vector from the typed create block,
/// rendering it verbatim field-for-field (dpsw-typestate task 4.1; design D6): every field the
/// [`DpswCfg`] accessor surface exposes gets its flag, never re-derived or defaulted
/// (`create_dpsw_in` contract; mc-backend "The create renders the compiled block exactly").
/// `--options` is one computed raw hex mask, emitted only when nonzero — an empty set sends no
/// flag, the [`dpseci_create_args`] idiom. The two dead/unobservable `dpsw_cfg` fields restool
/// still carries (`--mem-size`, and there is no create `--max-meters-per-if` at all) have no
/// [`DpswCfg`] accessor — the census signature drops them (`families/dpsw.rs`) — so they are
/// not rendered and restool applies its own 0 default. The container arg rides last, as the
/// dprc-script create recipe renders it.
pub(crate) fn build_dpsw_create_args(cfg: &DpswCfg, container: &str) -> Vec<String> {
    let mut args = vec![
        "--script".to_owned(),
        "dpsw".to_owned(),
        "create".to_owned(),
        format!("--num-ifs={}", cfg.num_ifs()),
    ];
    let mask = dpsw_options_mask(cfg.options());
    if mask != 0 {
        args.push(format!("--options=0x{mask:x}"));
    }
    args.push(format!("--max-vlans={}", cfg.max_vlans()));
    args.push(format!("--max-fdbs={}", cfg.max_fdbs()));
    args.push(format!("--max-fdb-entries={}", cfg.max_fdb_entries()));
    args.push(format!("--fdb-aging-time={}", cfg.fdb_aging_time()));
    args.push(format!("--max-fdb-mc-groups={}", cfg.max_fdb_mc_groups()));
    args.push(format!(
        "--component-type={}",
        dpsw_component_type_arg(cfg.component_type())
    ));
    args.push(format!(
        "--flooding-cfg={}",
        dpsw_flooding_cfg_arg(cfg.flooding_cfg())
    ));
    args.push(format!(
        "--broadcast-cfg={}",
        dpsw_broadcast_cfg_arg(cfg.broadcast_cfg())
    ));
    args.push(format!("--container={container}"));
    args
}

// ---- dpdmux create render (dpdmux-typestate task 5.1; bead dpaa2-controlplane-17y.13) ----

/// The restool `--method` value token for a [`Method`]. restool's `parse_dpdmux_method`
/// `strcmp`s the full `DPDMUX_METHOD_*` name, so the short [`Method::name`] spelling would be
/// refused (`restool/dpdmux_commands.c:696-726`). Adapter policy — the token spelling stays here.
const fn dpdmux_method_arg(m: Method) -> &'static str {
    match m {
        Method::None => "DPDMUX_METHOD_NONE",
        Method::Mac => "DPDMUX_METHOD_MAC",
        Method::CVlan => "DPDMUX_METHOD_C_VLAN",
        Method::CVlanMac => "DPDMUX_METHOD_C_VLAN_MAC",
        Method::Custom => "DPDMUX_METHOD_CUSTOM",
    }
}

/// Builds the `restool --script dpdmux create …` argument vector from the typed create block
/// (dpdmux-typestate task 5.1; design D5). `--options=DPDMUX_OPT_BRIDGE_EN` is always sent:
/// VEB is pinned adapter policy (design D5 (dpdmux-typestate); token in restool's
/// `options_map`, `restool/dpdmux_commands.c:270-274`). `--manip` and `--mem-size` are never
/// sent, so restool applies `DPDMUX_MANIP_NONE` and 0. `--custom-key-size` is DROPPED even
/// when [`DpdmuxCfg::sends_custom_key_size`] is set: presence alone fires restool's V5 gate and
/// kills the create on the pinned MC (DPDMUX-I6;
/// `restool/dpdmux_commands.c:761-765`, post-pin: checkout 76e9a62). The container arg
/// rides last.
pub(crate) fn build_dpdmux_create_args(cfg: &DpdmuxCfg, container: &str) -> Vec<String> {
    vec![
        "--script".to_owned(),
        "dpdmux".to_owned(),
        "create".to_owned(),
        format!("--num-ifs={}", cfg.num_ifs),
        "--options=DPDMUX_OPT_BRIDGE_EN".to_owned(),
        format!("--method={}", dpdmux_method_arg(cfg.method)),
        format!("--default-if={}", cfg.default_if),
        format!("--max-dmat-entries={}", cfg.max_dmat_entries),
        format!("--max-mc-groups={}", cfg.max_mc_groups),
        format!("--container={container}"),
    ]
}

// ---- dpsw info typed parse + assembly (dpsw-typestate task 4.2; bead dpaa2-controlplane-dbf.13) ----

/// The 13 per-interface counter rows `restool dpsw info` renders on this board, verbatim and in
/// print order (`docs/baseline/dpsw.md` "Command surface"; `results/V-DPSW-4-rev1/`). Adapter
/// policy — the verbatim vocabulary lives in the southbound, the `DPMAC_COUNTERS_1039` precedent
/// (ADR-0018).
const DPSW_COUNTERS: [&str; 13] = [
    "dpsw_cnt_ing_frame",
    "dpsw_cnt_ing_byte",
    "dpsw_cnt_ing_fltr_frame",
    "dpsw_cnt_ing_frame_discard",
    "dpsw_cnt_ing_mcast_frame",
    "dpsw_cnt_ing_mcast_byte",
    "dpsw_cnt_ing_bcast_frame",
    "dpsw_cnt_ing_bcast_bytes",
    "dpsw_cnt_egr_frame",
    "dpsw_cnt_egr_byte",
    "dpsw_cnt_egr_frame_discard",
    "dpsw_cnt_egr_stp_frame_discard",
    "dpsw_cnt_ing_no_buffer_discard",
];

/// The 12 per-interface counter rows `restool dpdmux info` renders, verbatim and in print order
/// (`restool/dpdmux_commands.c` `dpdmux_counters[]`; `results/V-DPDMUX-1-rev2/step-2-probe-0.txt`).
/// Adapter policy, the [`DPSW_COUNTERS`] precedent (ADR-0018).
pub(crate) const DPDMUX_COUNTERS: [&str; 12] = [
    "ingress_all_frames",
    "ingress_all_bytes",
    "ingress_filtered_frames",
    "ingress_discarded_frames",
    "ingress_multicast_frames",
    "ingress_multicast_bytes",
    "ingress_broadcast_frames",
    "ingress_broadcast_bytes",
    "egress_all_frames",
    "egress_all_bytes",
    "egress_discarded_frames",
    "ingress_nobuffer_discards",
];

/// Classifies the rendered counter rows against a per-interface vocabulary ([`DPSW_COUNTERS`] or
/// [`DPDMUX_COUNTERS`]; DPSW-I7; the dpmac [`classify_dpmac_counters`] idiom). Each vocabulary row
/// whose rendered name matches at its position reads a [`DpswCounterRead::Known`] value — a
/// present-but-zero counter is `Known(0)`; a row past a mid-list truncation (or a name deviation)
/// is [`DpswCounterRead::Unread`], carried not zero-filled (`docs/baseline/dpsw.md` "Silent-failure
/// notes").
pub(crate) fn classify_if_counters(vocab: &[&str], rows: &[(String, u64)]) -> DpswCounterReadout {
    DpswCounterReadout::new(
        vocab
            .iter()
            .enumerate()
            .map(|(i, &name)| {
                let read = match rows.get(i) {
                    Some((rendered, v)) if rendered == name => DpswCounterRead::Known(*v),
                    _ => DpswCounterRead::Unread,
                };
                (name.to_owned(), read)
            })
            .collect(),
    )
}

/// Decodes a raw `dpsw_attr.options` mask into the typed observation — the inverse of
/// [`dpsw_opt_bit`], the [`decode_dpseci_options`] idiom. Named vocabulary bits become flags;
/// each remaining set bit rides as a per-bit [`DpswRawEscape`], so an unnamed firmware bit is
/// attributed, never merged into the named flags (dpseci-hardening design D1). restool blanks its
/// decoded name list on an unknown bit, so the raw mask — not the names — is decoded here
/// (`docs/baseline/dpsw.md` "Silent-failure notes").
pub(crate) fn decode_dpsw_options(raw: u32) -> ObservedOpts {
    let mut opts = ObservedOpts::empty();
    let mut consumed = 0u32;
    for flag in DpswOpt::MC_VOCABULARY {
        let bit = dpsw_opt_bit(flag);
        if raw & bit != 0 {
            opts = opts.with_named(flag);
            consumed |= bit;
        }
    }
    let unnamed = raw & !consumed;
    for bit_pos in 0..u32::BITS {
        let bit = 1u32 << bit_pos;
        if unnamed & bit != 0 {
            opts = opts.with_escape(DpswRawEscape::new(bit));
        }
    }
    opts
}

/// Parses a `dpsw_attr.options value is:` token, accepting the decimal form the board capture
/// shows (`0`) and the hex form restool renders elsewhere (`0x…`). `None` on an unparsable token
/// leaves the options honestly absent, never a defaulted empty set.
fn parse_dpsw_opt_mask(tok: &str) -> Option<u32> {
    tok.strip_prefix("0x").map_or_else(
        || tok.parse::<u32>().ok(),
        |h| u32::from_str_radix(h, 16).ok(),
    )
}

/// Decodes a `component_type:` or `flooding cfg:` token by inverting the create render spelling
/// (single source: [`dpsw_component_type_arg`]/[`dpsw_flooding_cfg_arg`]; the 2-variant sets
/// mirror `families/dpsw.rs` `*_VARIANTS`, ADR-0014). A token outside the vocabulary reads
/// `None` — an honest unknown, never a wrong variant. `broadcast cfg:` does NOT invert cleanly;
/// it has its own [`decode_broadcast_cfg`].
fn decode_component_type(tok: &str) -> Option<ComponentType> {
    [ComponentType::CVlan, ComponentType::SVlan]
        .into_iter()
        .find(|&c| dpsw_component_type_arg(c) == tok)
}

fn decode_flooding_cfg(tok: &str) -> Option<FloodingCfg> {
    [FloodingCfg::PerVlan, FloodingCfg::PerFdb]
        .into_iter()
        .find(|&f| dpsw_flooding_cfg_arg(f) == tok)
}

/// Decodes a `broadcast cfg:` token across restool's print/parse asymmetry. The PRINT path
/// emits the typo'd `DPSW_BRODCAST_PER_FDB` (missing `A`) for `PER_FDB` unconditionally
/// (`dpsw_commands.c:618-619`), while the CREATE parser accepts only the correct
/// `DPSW_BROADCAST_PER_FDB` (`dpsw_commands.c:318-319`). The kernel-bindable cfg requires
/// broadcast `PER_FDB` (DPSW-I1), so every converged board dpsw reads back the typo'd token —
/// both spellings decode to [`BroadcastCfg::PerFdb`], else the census is permanently
/// unobservable on the only shape we create. The write side is unchanged: its twin
/// [`dpsw_broadcast_cfg_arg`] stays the single source of the correct create spellings, which
/// the two canonical tokens here still invert.
fn decode_broadcast_cfg(tok: &str) -> Option<BroadcastCfg> {
    if tok == "DPSW_BRODCAST_PER_FDB" {
        return Some(BroadcastCfg::PerFdb);
    }
    [BroadcastCfg::PerObject, BroadcastCfg::PerFdb]
        .into_iter()
        .find(|&b| dpsw_broadcast_cfg_arg(b) == tok)
}

/// Decodes a per-interface `connection:` token: `none` is an explicit [`DpswIfFace::Disconnected`],
/// a `family.N` object is [`DpswIfFace::Connected`], any other token (and, at the caller, an
/// absent line) is [`DpswIfFace::Unobservable`] — a blanked connection line is not freedom
/// (DPSW-I7; `docs/baseline/dpsw.md` "Silent-failure notes").
pub(crate) fn decode_dpsw_connection(tok: &str) -> DpswIfFace {
    if tok == "none" {
        return DpswIfFace::Disconnected;
    }
    match tok.split_once('.') {
        Some((kind, idx)) => {
            match (
                ALL_FAMILIES.iter().copied().find(|f| f.as_str() == kind),
                idx.parse::<u32>(),
            ) {
                (Some(fam), Ok(n)) => DpswIfFace::Connected(ObjectRef::new(fam, n)),
                _ => DpswIfFace::Unobservable,
            }
        }
        None => DpswIfFace::Unobservable,
    }
}

fn parse_if_link_state(tok: &str) -> Option<IfLinkState> {
    match tok {
        "up" => Some(IfLinkState::Up),
        "down" => Some(IfLinkState::Down),
        "n/a" => Some(IfLinkState::NotApplicable),
        _ => None,
    }
}

/// Accumulates one `interface N:` block's lines before it is frozen into a [`DpswIfDetail`].
#[derive(Default)]
struct IfAccum {
    face: Option<DpswIfFace>,
    link: Option<IfLinkState>,
    taildrop_enabled: Option<bool>,
    taildrop_units: Option<String>,
    taildrop_threshold: Option<u32>,
    max_frame_length: Option<u32>,
    counters: Vec<(String, u64)>,
}

impl IfAccum {
    /// Absorbs one tab-indented per-interface line (already trimmed).
    fn absorb(&mut self, line: &str) {
        if let Some(r) = line.strip_prefix("connection:") {
            self.face = Some(decode_dpsw_connection(r.trim()));
        } else if let Some(r) = line.strip_prefix("link state:") {
            self.link = parse_if_link_state(r.trim());
        } else if let Some(r) = line.strip_prefix("Taildrop enabled:") {
            self.taildrop_enabled = Some(r.trim() == "true");
        } else if let Some(r) = line.strip_prefix("Taildrop units:") {
            self.taildrop_units = Some(r.trim().to_owned());
        } else if let Some(r) = line.strip_prefix("Taildrop threshold:") {
            self.taildrop_threshold = r.trim().parse().ok();
        } else if let Some(r) = line.strip_prefix("max frame length:") {
            self.max_frame_length = r.trim().parse().ok();
        } else if ["dpsw_cnt_", "ingress_", "egress_"]
            .iter()
            .any(|p| line.starts_with(p))
            && let Some((name, val)) = line.split_once(':')
            && let Ok(v) = val.trim().parse::<u64>()
        {
            self.counters.push((name.trim().to_owned(), v));
        }
    }

    /// Freezes the block into its typed detail: an absent `connection:` line is `Unobservable`,
    /// the taildrop is carried only when all three lines were present, counters are
    /// vocabulary-checked.
    fn freeze(self) -> DpswIfDetail {
        let taildrop = match (
            self.taildrop_enabled,
            self.taildrop_units,
            self.taildrop_threshold,
        ) {
            (Some(enabled), Some(units), Some(threshold)) => Some(Taildrop {
                enabled,
                units,
                threshold,
            }),
            _ => None,
        };
        DpswIfDetail {
            face: self.face.unwrap_or(DpswIfFace::Unobservable),
            link: self.link,
            taildrop,
            max_frame_length: self.max_frame_length,
            counters: classify_if_counters(&DPSW_COUNTERS, &self.counters),
        }
    }
}

/// Absorbs one top-level (non-indented) attribute line into the detail (already trimmed). Each
/// absent line stays `None` — an honest unknown the census reads as unobservable (DPSW-I7).
fn absorb_dpsw_attr(detail: &mut DpswDetail, line: &str) {
    if let Some(r) = line.strip_prefix("dpsw_attr.options value is:") {
        if let Some(raw) = parse_dpsw_opt_mask(r.trim()) {
            detail.options = Some(decode_dpsw_options(raw));
        }
    } else if let Some(r) = line.strip_prefix("max VLANs:") {
        detail.max_vlans = r.trim().parse().ok().and_then(|v| MaxVlans::new(v).ok());
    } else if let Some(r) = line.strip_prefix("max FDB entries:") {
        detail.max_fdb_entries = r
            .trim()
            .parse()
            .ok()
            .and_then(|v| MaxFdbEntries::new(v).ok());
    } else if let Some(r) = line.strip_prefix("max FDB MC groups:") {
        detail.max_fdb_mc_groups = r
            .trim()
            .parse()
            .ok()
            .and_then(|v| MaxFdbMcGroups::new(v).ok());
    } else if let Some(r) = line.strip_prefix("max FDBs:") {
        detail.max_fdbs = r.trim().parse().ok().and_then(|v| MaxFdbs::new(v).ok());
    } else if let Some(r) = line.strip_prefix("FDB aging time:") {
        detail.fdb_aging_time = r
            .trim()
            .parse()
            .ok()
            .and_then(|v| FdbAgingTime::new(v).ok());
    } else if let Some(r) = line.strip_prefix("frame storage memory size:") {
        detail.mem_size = r.trim().parse().ok();
    } else if let Some(r) = line.strip_prefix("number of interfaces:") {
        detail.num_ifs = r.trim().parse().ok().and_then(|v| NumIfs::new(v).ok());
    } else if let Some(r) = line.strip_prefix("component_type:") {
        detail.component_type = decode_component_type(r.trim());
    } else if let Some(r) = line.strip_prefix("flooding cfg:") {
        detail.flooding_cfg = decode_flooding_cfg(r.trim());
    } else if let Some(r) = line.strip_prefix("broadcast cfg:") {
        detail.broadcast_cfg = decode_broadcast_cfg(r.trim());
    }
}

/// Assembles the raw `dpsw info` lines into the typed [`DpswDetail`] (dpsw-typestate task 4.2,
/// dpsw-typestate design D6). Non-indented lines are top-level attributes; a `interface N:` header opens a
/// tab-indented per-interface block that runs until the next non-indented line. Every absent
/// line is an honest unknown, never a defaulted value (DPSW-I7).
pub(crate) fn assemble_dpsw_detail(raw: &parse::RawDpswInfo) -> DpswDetail {
    let mut detail = DpswDetail {
        num_ifs: None,
        max_vlans: None,
        max_fdbs: None,
        max_fdb_entries: None,
        fdb_aging_time: None,
        max_fdb_mc_groups: None,
        component_type: None,
        flooding_cfg: None,
        broadcast_cfg: None,
        mem_size: None,
        options: None,
        ifaces: BTreeMap::new(),
    };
    let mut cur: Option<(u32, IfAccum)> = None;
    let flush = |detail: &mut DpswDetail, cur: Option<(u32, IfAccum)>| {
        if let Some((n, acc)) = cur {
            detail.ifaces.insert(n, acc.freeze());
        }
    };
    for line in &raw.lines {
        let indented = line.starts_with([' ', '\t']);
        let trimmed = line.trim();
        if indented {
            if let Some((_, acc)) = cur.as_mut() {
                acc.absorb(trimmed);
            }
            continue;
        }
        if let Some(rest) = trimmed.strip_prefix("interface ") {
            flush(&mut detail, cur.take());
            if let Ok(n) = rest.trim_end_matches(':').trim().parse::<u32>() {
                cur = Some((n, IfAccum::default()));
            }
            continue;
        }
        flush(&mut detail, cur.take());
        absorb_dpsw_attr(&mut detail, trimmed);
    }
    flush(&mut detail, cur.take());
    detail
}

// ---- dpdmux info typed parse + assembly (dpdmux-typestate task 5.2; bead dpaa2-controlplane-17y.14) ----

/// Each named dpdmux option flag's wire bit, from `restool/mc_v10/fsl_dpdmux.h`
/// (`DPDMUX_OPT_BRIDGE_EN` 0x2 :51, `CLS_MASK_SUPPORT` 0x20 :53, `AUTO_MAX_FRAME_LEN` 0x40
/// :58). Adapter policy (ADR-0018); the wildcard-free match forces a new flag to state its bit.
pub(crate) const fn dpdmux_opt_bit(opt: DpdmuxOpt) -> u64 {
    match opt {
        DpdmuxOpt::BridgeEn => 0x2,
        DpdmuxOpt::ClsMaskSupport => 0x20,
        DpdmuxOpt::AutoMaxFrameLen => 0x40,
    }
}

/// Decodes the raw `dpdmux_attr.options` mask, the [`decode_dpsw_options`] idiom: named bits
/// become flags, each other set bit a per-bit [`DpdmuxRawEscape`]. restool prints no names on
/// an unknown bit (`restool/dpdmux_commands.c:388-391`), so the raw mask is decoded here.
pub(crate) fn decode_dpdmux_options(raw: u64) -> DpdmuxOpts {
    let mut opts = DpdmuxOpts::empty();
    let mut consumed = 0u64;
    for flag in DpdmuxOpt::MC_VOCABULARY {
        let bit = dpdmux_opt_bit(flag);
        if raw & bit != 0 {
            opts = opts.with_named(flag);
            consumed |= bit;
        }
    }
    let unnamed = raw & !consumed;
    for bit_pos in 0..u64::BITS {
        let bit = 1u64 << bit_pos;
        if unnamed & bit != 0 {
            opts = opts.with_escape(DpdmuxRawEscape::new(bit));
        }
    }
    opts
}

/// Decodes a `DPDMUX address table method:` token by inverting [`dpdmux_method_arg`]. An
/// unknown token is `None`, an honest unknown, never a wrong variant.
fn decode_dpdmux_method(tok: &str) -> Option<Method> {
    [
        Method::None,
        Method::Mac,
        Method::CVlan,
        Method::CVlanMac,
        Method::Custom,
    ]
    .into_iter()
    .find(|&m| dpdmux_method_arg(m) == tok)
}

/// Absorbs one top-level attribute line into the detail (already trimmed). An absent or
/// unparsable line stays `None`, never zero.
fn absorb_dpdmux_attr(detail: &mut DpdmuxDetail, line: &str) {
    if let Some(r) = line.strip_prefix("dpdmux id:") {
        detail.id = r.trim().parse().ok();
    } else if let Some(r) = line.strip_prefix("plugged state:") {
        detail.plugged = match r.trim() {
            "plugged" => Some(true),
            "unplugged" => Some(false),
            _ => None,
        };
    } else if let Some(r) = line.strip_prefix("dpdmux_attr.options value is:") {
        // `%#llx` prints zero as a bare `0`, so both forms parse.
        let tok = r.trim();
        detail.options = tok
            .strip_prefix("0x")
            .map_or_else(|| tok.parse().ok(), |h| u64::from_str_radix(h, 16).ok())
            .map(decode_dpdmux_options);
    } else if let Some(r) = line.strip_prefix("DPDMUX address table method:") {
        detail.method = decode_dpdmux_method(r.trim());
    } else if let Some(r) = line.strip_prefix("DPDMUX manipulation type:") {
        detail.manip = Some(r.trim().to_owned());
    } else if let Some(r) =
        line.strip_prefix("number of interfaces (excluding the uplink interface):")
    {
        detail.num_ifs = r.trim().parse().ok();
    } else if let Some(r) = line.strip_prefix("default interface:") {
        detail.default_if = r.trim().parse().ok();
    } else if let Some(r) = line.strip_prefix("frame storage memory size:") {
        detail.mem_size = r.trim().parse().ok();
    } else if let Some(r) = line.strip_prefix("max_dmat_entries:") {
        detail.max_dmat_entries = r.trim().parse().ok();
    } else if let Some(r) = line.strip_prefix("max_mc_groups:") {
        detail.max_mc_groups = r.trim().parse().ok();
    } else if let Some(r) = line.strip_prefix("max_vlan_ids:") {
        detail.max_vlan_ids = r.trim().parse().ok();
    } else if let Some(r) = line.strip_prefix("custom_key_size:") {
        detail.custom_key_size = r.trim().parse().ok();
    }
}

/// Assembles the raw `dpdmux info` lines into the typed [`DpdmuxDetail`]
/// (dpdmux-typestate task 5.2), the [`assemble_dpsw_detail`] walk. Each `interface N:` block
/// reuses the dpsw [`IfAccum`] for its shared `connection:`/`link state:`/`max frame length:`
/// and counter lines, the counters classified against [`DPDMUX_COUNTERS`]; an absent
/// connection line freezes [`DpswIfFace::Unobservable`]. A gated line the MC
/// did not print stays `None`, never zero.
/// mc-backend delta (dpdmux-typestate) "A version-gated field is honest, not zero"
pub(crate) fn assemble_dpdmux_detail(raw: &parse::RawDpdmuxInfo) -> DpdmuxDetail {
    let mut detail = DpdmuxDetail {
        id: None,
        plugged: None,
        options: None,
        method: None,
        manip: None,
        num_ifs: None,
        default_if: None,
        mem_size: None,
        max_dmat_entries: None,
        max_mc_groups: None,
        max_vlan_ids: None,
        custom_key_size: None,
        ifaces: BTreeMap::new(),
    };
    let mut cur: Option<(u32, IfAccum)> = None;
    let flush = |detail: &mut DpdmuxDetail, cur: Option<(u32, IfAccum)>| {
        if let Some((n, acc)) = cur {
            let counters = classify_if_counters(&DPDMUX_COUNTERS, &acc.counters);
            let read = acc.freeze();
            detail.ifaces.insert(
                n,
                DpdmuxIfDetail {
                    face: read.face,
                    link: read.link,
                    max_frame_length: read.max_frame_length,
                    counters,
                },
            );
        }
    };
    for line in &raw.lines {
        let trimmed = line.trim();
        if line.starts_with([' ', '\t']) {
            if let Some((_, acc)) = cur.as_mut() {
                acc.absorb(trimmed);
            }
            continue;
        }
        if let Some(rest) = trimmed.strip_prefix("interface ") {
            flush(&mut detail, cur.take());
            if let Ok(n) = rest.trim_end_matches(':').trim().parse::<u32>() {
                cur = Some((n, IfAccum::default()));
            }
            continue;
        }
        flush(&mut detail, cur.take());
        absorb_dpdmux_attr(&mut detail, trimmed);
    }
    flush(&mut detail, cur.take());
    detail
}

/// Renders a child-DPRC option mask into the `--options=` argument for `dprc create`,
/// or `None` when it is the restool default. The default mask
/// (`SPAWN|ALLOC|OBJ_CREATE|IRQ_CFG`) is applied by restool when `--options` is omitted
/// (DPRC-I4; `docs/baseline/dprc.md` "create details"), so the common consumer-container
/// case issues no `--options` at all. A non-default mask renders the set bits as their
/// `DPRC_CFG_OPT_*` tokens; the lifecycle [`dprc::Options`] carries only the four
/// refusal-gating bits, which is exactly what the derivation varies.
fn render_options(options: dprc::Options) -> Option<String> {
    if options == dprc::Options::DEFAULT {
        return None;
    }
    // Same table the decoder reads (review M11; PASS3-F9): render the set bits' tokens.
    let bits: Vec<&str> = parse::OPTION_BITS
        .iter()
        .filter(|b| (b.get)(options))
        .map(|b| b.token)
        .collect();
    Some(format!("--options={}", bits.join(",")))
}

/// Every bit `print_dprc_options` names, restool's `ALL_DPRC_OPTS`
/// (`restool/dprc_commands.c`:46-53).
const PRINTED_DPRC_OPTS: u32 = 0x1 | 0x2 | 0x4 | 0x8 | 0x20 | 0x40 | 0x80;

/// The raw mask restool's `dprc create` sends for `options`: its own default, `IRQ_CFG`
/// included, when the shim omits `--options`, else the rendered tokens' bits
/// (`restool/dprc_commands.c`:1186-1198).
pub(crate) fn dprc_options_mask(options: dprc::Options) -> u32 {
    if options == dprc::Options::DEFAULT {
        return 0x1 | 0x2 | 0x4 | 0x40;
    }
    parse::OPTION_BITS
        .iter()
        .filter(|b| (b.get)(options))
        .fold(0, |mask, b| mask | b.bit)
}

/// A raw `GET_ATTR` options mask read as [`parse::parse_dprc_info`] reads restool's print of
/// it: an unnamed bit makes restool print no token at all, so every option reads unset
/// (`print_dprc_options`, `restool/dprc_commands.c`:894-921).
pub(crate) fn decode_dprc_options(raw: u32) -> dprc::Options {
    let mut options = dprc::Options {
        spawn: false,
        alloc: false,
        obj_create: false,
        topology_changes: false,
    };
    if raw & !PRINTED_DPRC_OPTS == 0 {
        for bit in parse::OPTION_BITS.iter().filter(|b| raw & b.bit != 0) {
            (bit.set)(&mut options);
        }
    }
    options
}

/// The restool `--channel-mode` token for a [`ChannelMode`] (`docs/baseline/dpio.md`
/// "Option inventory": `DPIO_LOCAL_CHANNEL` | `DPIO_NO_CHANNEL`, case-sensitive). Adapter
/// policy — the token spelling stays in the southbound (ADR-0018), never on the domain
/// surface; the mode is dead in the kernel (DPIO-I3) but restool still requires it.
const fn channel_mode_arg(mode: ChannelMode) -> &'static str {
    match mode {
        ChannelMode::LocalChannel => "DPIO_LOCAL_CHANNEL",
        ChannelMode::NoChannel => "DPIO_NO_CHANNEL",
    }
}

/// The 28 counter rows restool 2.4 renders on an MC 10.39 board, verbatim and in print
/// order (`docs/baseline/dpmac.md` "Counter skew": 28 of 62 printed, the rest silently
/// refused; DPMAC-I7). Adapter policy — the firmware-version vocabulary lives in the
/// southbound, never on dpaa2-api's representative 5-row `Counter` slice (dpmac-typestate
/// design D4; ADR-0018). Derived from restool's `dpaa2_mac_counters[]` table rows whose
/// `fsl_dpmac.h` enum id is among the 10.39 flib's first 28, and cross-checked against an
/// operator board capture (2026-10-02, values withheld); board re-validation rides
/// dpmac-typestate task 5.3.
pub(crate) const DPMAC_COUNTERS_1039: [&str; 28] = [
    "rx all frames",
    "rx frames ok",
    "rx frame errors",
    "rx frame discards",
    "rx u-cast",
    "rx b-cast",
    "rx m-cast",
    "rx 64 bytes",
    "rx 65-127 bytes",
    "rx 128-255 bytes",
    "rx 256-511 bytes",
    "rx 512-1023 bytes",
    "rx 1024-1518 bytes",
    "rx 1519-max bytes",
    "rx frags",
    "rx jabber",
    "rx align errors",
    "rx oversized",
    "rx pause",
    "rx bytes",
    "tx frames ok",
    "tx u-cast",
    "tx m-cast",
    "tx b-cast",
    "tx frame errors",
    "tx undersized",
    "tx b-pause",
    "tx bytes",
];

/// Maps restool's `DPMAC_ETH_IF_*` token to the typed interface (dpmac-typestate design D4;
/// `docs/baseline/dpmac.md` "Option inventory"): `USXGMII` is the corpus's one named
/// protocol; every other token (XFI, CAUI, …) rides the RCW `SerDes` protocol and reads
/// [`EthIf::OtherSerdesProtocol`]. Adapter policy — the token spelling stays here (ADR-0018).
pub(crate) fn map_dpmac_eth_if(token: &str) -> EthIf {
    if token == "DPMAC_ETH_IF_USXGMII" {
        EthIf::Usxgmii
    } else {
        EthIf::OtherSerdesProtocol
    }
}

/// Classifies the rendered counter rows against the 10.39 vocabulary (DPMAC-I7;
/// dpmac-typestate design D4). An exact sequence match (count and names, in render order)
/// reads each row as a [`CounterRead::Known`] value — a present-but-zero counter is
/// `Known(0)`, never absent. Any deviation — short, over, reordered, or an unknown name —
/// is a typed [`CounterReadout::VersionSignal`] carrying expected-vs-got and every rendered
/// row marked by vocabulary membership, then each vocabulary row that did not come as
/// [`CounterRead::NotRead`] (`dpmac.qnt` `classifyCounters`), never a parse
/// error and never a zero-fill: restool silently skips refused counters, so the row set is
/// the only honest signal (`docs/baseline/dpmac.md` "Silent-failure notes"). A match carries
/// each verbatim restool row name beside its value, so the display labels rows by name rather
/// than positionally against the model's representative slice (dpmac-hardening design D2).
pub(crate) fn classify_dpmac_counters(rows: &[(String, u64)]) -> CounterReadout {
    let matches_vocabulary = rows.len() == DPMAC_COUNTERS_1039.len()
        && rows
            .iter()
            .zip(DPMAC_COUNTERS_1039)
            .all(|((rendered, _), expected)| rendered.as_str() == expected);
    if matches_vocabulary {
        CounterReadout::Vocabulary(
            rows.iter()
                .map(|(name, v)| (name.clone(), CounterRead::Known(*v)))
                .collect(),
        )
    } else {
        let came = |expected: &&str| rows.iter().any(|(rendered, _)| rendered == expected);
        let read = rows.iter().map(|(rendered, value)| CounterRow {
            counter: rendered.clone(),
            value: CounterRead::Known(*value),
            expected: DPMAC_COUNTERS_1039.contains(&rendered.as_str()),
        });
        let missing = DPMAC_COUNTERS_1039
            .iter()
            .filter(|expected| !came(expected))
            .map(|expected| CounterRow {
                counter: (*expected).to_owned(),
                value: CounterRead::NotRead,
                expected: true,
            });
        CounterReadout::VersionSignal {
            expected: DPMAC_COUNTERS_1039.len(),
            got: rows.len(),
            rows: read.chain(missing).collect(),
        }
    }
}

// ---- shared argv builders (mc-portal-backend design D16) ----
// The intent verbs and the wire primitives (`crate::wire`) both render through these, so
// restool ergonomics stay single-sourced across the two ports.

/// `dprc sync`: the root bus rescan.
pub(crate) const SYNC_ARGV: [&str; 2] = ["dprc", "sync"];

fn owned(parts: &[&str]) -> Vec<String> {
    parts.iter().map(|s| (*s).to_owned()).collect()
}

/// `restool --script <family> create [flags…] --container=<c>`: the create shape whose
/// `--script` output is the bare created name.
pub(crate) fn script_create_argv(
    family: Family,
    flags: &[&str],
    container: impl std::fmt::Display,
) -> Vec<String> {
    let mut argv = owned(&["--script", family.as_str(), "create"]);
    argv.extend(owned(flags));
    argv.push(format!("--container={container}"));
    argv
}

/// `restool --script dpio create --channel-mode=<m> --container=<c> --num-priorities=<n>`: the
/// one argv of a dpio create, which the act and the wire shape both render.
pub(crate) fn dpio_create_argv(cfg: DpioCfg, container: impl std::fmt::Display) -> Vec<String> {
    let mut argv = owned(&["--script", "dpio", "create"]);
    argv.push(format!("--channel-mode={}", channel_mode_arg(cfg.mode)));
    argv.push(format!("--container={container}"));
    argv.push(format!("--num-priorities={}", cfg.priorities.get()));
    argv
}

/// `dprc set-label <object> --label=<label>`; restool finds the holding container itself.
pub(crate) fn set_label_argv(object: impl std::fmt::Display, label: &ConstructName) -> Vec<String> {
    vec![
        "dprc".to_owned(),
        "set-label".to_owned(),
        object.to_string(),
        format!("--label={label}"),
    ]
}

/// `dprc assign <container> --object=<o> [--child=<c>] [--plugged=<0|1>]`: one verb bears
/// both the re-parent and the plug face.
pub(crate) fn assign_argv(
    container: impl std::fmt::Display,
    object: impl std::fmt::Display,
    child: Option<DprcId>,
    plugged: Option<bool>,
) -> Vec<String> {
    let mut argv = vec![
        "dprc".to_owned(),
        "assign".to_owned(),
        container.to_string(),
        format!("--object={object}"),
    ];
    if let Some(child) = child {
        argv.push(format!("--child={child}"));
    }
    if let Some(plugged) = plugged {
        argv.push(format!("--plugged={}", u8::from(plugged)));
    }
    argv
}

/// `dprc unassign <parent> --child=<c> --object=<o>`: pulls `object` up out of `child`.
pub(crate) fn unassign_argv(parent: DprcId, child: DprcId, object: ObjectRef) -> Vec<String> {
    vec![
        "dprc".to_owned(),
        "unassign".to_owned(),
        parent.to_string(),
        format!("--child={child}"),
        format!("--object={object}"),
    ]
}

/// `dprc connect <ancestor> --endpoint1=<a> --endpoint2=<b>`.
pub(crate) fn connect_argv(
    ancestor: impl std::fmt::Display,
    a: impl std::fmt::Display,
    b: impl std::fmt::Display,
) -> Vec<String> {
    vec![
        "dprc".to_owned(),
        "connect".to_owned(),
        ancestor.to_string(),
        format!("--endpoint1={a}"),
        format!("--endpoint2={b}"),
    ]
}

/// `dprc disconnect <ancestor> --endpoint=<e>`: singular, since either end names the
/// whole edge.
pub(crate) fn disconnect_argv(
    ancestor: impl std::fmt::Display,
    endpoint: impl std::fmt::Display,
) -> Vec<String> {
    vec![
        "dprc".to_owned(),
        "disconnect".to_owned(),
        ancestor.to_string(),
        format!("--endpoint={endpoint}"),
    ]
}

/// `dprc set-locked <container> --locked=<0|1>`.
pub(crate) fn set_locked_argv(container: DprcId, locked: bool) -> Vec<String> {
    vec![
        "dprc".to_owned(),
        "set-locked".to_owned(),
        container.to_string(),
        format!("--locked={}", u8::from(locked)),
    ]
}

/// `dpni update <dpni> --mac-addr=<mac>`, the one post-create attribute restool mutates.
pub(crate) fn set_mac_argv(dpni: DpniId, mac: dpaa2_api::core::model::MacAddr) -> Vec<String> {
    vec![
        "dpni".to_owned(),
        "update".to_owned(),
        dpni.to_string(),
        format!("--mac-addr={mac}"),
    ]
}

/// `<family> destroy <object>`.
pub(crate) fn destroy_argv(family: Family, object: impl std::fmt::Display) -> Vec<String> {
    vec![
        family.as_str().to_owned(),
        "destroy".to_owned(),
        object.to_string(),
    ]
}

/// The typed reference of a created object from a `--script` create's output: the family
/// is the caller's, only the ordinal is read back.
pub(crate) fn created_ref(family: Family, out: &str) -> Result<ObjectRef, Error> {
    let obj = parse::parse_object_ref(out)
        .ok_or_else(|| Error::Parse(format!("no object id in `{}`", out.trim())))?;
    let ordinal = obj
        .rsplit_once('.')
        .and_then(|(_, n)| n.parse::<u32>().ok())
        .ok_or_else(|| Error::Parse(format!("no ordinal in created `{obj}`")))?;
    Ok(ObjectRef::new(family, ordinal))
}

/// `restool`-backed [`McControl`] implementation.
///
/// Generic over [`Runner`] so parsing and command construction are testable with
/// recorded output and no board.
pub struct RestoolMc<R: Runner> {
    runner: R,
    /// The container the shim was opened at (object-mutations task 3.9.1).
    root: DprcId,
    /// The root's `dprc.N` name, as restool is given it.
    container: String,
    /// Number of CPU cores; caps the host-derived queue fallback and reports the
    /// inventory cpu count (matches `ls-addni`).
    cores: usize,
    /// The host-derived DPNI Rx/Tx queue count, used only as the unsized-cfg fallback.
    queues: usize,
}

/// Best-effort CPU core count for the host-derived queue fallback and inventory cpus.
pub(crate) fn default_cores() -> usize {
    std::thread::available_parallelism().map_or(1, std::num::NonZeroUsize::get)
}

impl RestoolMc<RestoolRunner> {
    /// Builds a shim driving the real `restool` against `root`.
    #[must_use]
    pub fn new(root: DprcId) -> Self {
        Self::with_runner(RestoolRunner::new(), root)
    }
}

impl<R: Runner> RestoolMc<R> {
    /// Builds a shim over an explicit runner and root container.
    pub fn with_runner(runner: R, root: DprcId) -> Self {
        let cores = default_cores();
        Self {
            runner,
            root,
            container: root.to_string(),
            cores,
            queues: cores,
        }
    }

    /// Overrides the host-derived fallback queue count — used only when a `Create`
    /// carries the unsized marker (`num_queues == 0`); a compiled nonzero value is
    /// honored exactly and never overridden here. Clamped to the core count, mirroring
    /// `ls-addni` (`num_dpcons = min(num_queues, nproc)`).
    #[must_use]
    pub fn with_queues(mut self, queues: usize) -> Self {
        self.queues = queues.clamp(1, self.cores);
        self
    }

    /// Overrides the assumed core count (primarily for tests). Also re-clamps queues.
    #[must_use]
    pub fn with_cores(mut self, cores: usize) -> Self {
        self.cores = cores.max(1);
        self.queues = self.queues.clamp(1, self.cores);
        self
    }

    /// `restool --script <type> create …` then plug the result into the container,
    /// stamping it with the providing construct's name. Returns the created object
    /// reference (e.g. `dpcon.5`). A pool-family companion carries no identity of its
    /// own: the label names the construct that provides it, so the object is readable in
    /// bare restool and — the name being in the declared set — recognized as ours next
    /// pass (ADR-0010 §4 as refined by ADR-0015 decisions 13 + 14). A stamp failure
    /// simply propagates.
    fn create_and_plug(
        &self,
        create_args: &[&str],
        label: &ConstructName,
        container: Option<DprcId>,
    ) -> Result<String, Error> {
        let out = self.run_verb(create_args)?;
        let obj = parse::parse_object_ref(&out)
            .ok_or_else(|| Error::Parse(format!("no object id in `{}`", out.trim())))?
            .to_owned();
        self.assign_plugged(&obj, &self.container_name(container))?;
        self.stamp_label(&obj, label)?;
        Ok(obj)
    }

    /// The `dprc.N` name a pool verb targets: the explicit child when given, else the
    /// shim's own root container — the create-verb default, mirroring how the rest of the
    /// shim operates in `self.container` (pool-objects task 3.1).
    fn container_name(&self, container: Option<DprcId>) -> String {
        container.map_or_else(|| self.container.clone(), |id| id.to_string())
    }

    /// `restool --script <family> create …` → stamp `label` → plug (via
    /// [`Self::create_and_plug`]), recovering the created object as a typed [`ObjectRef`]
    /// of `family`. The delta→id dispatch edge calls this N times for a grow
    /// (pool-objects design D2); `create_and_plug` returns the raw `family.N` token, and
    /// the family is known at the call site, so only the ordinal is parsed back.
    fn pool_create(
        &self,
        family: Family,
        create_args: &[&str],
        label: &ConstructName,
        container: Option<DprcId>,
    ) -> Result<ObjectRef, Error> {
        let obj = self.create_and_plug(create_args, label, container)?;
        created_ref(family, &obj)
    }

    /// `restool dprc set-label <obj> --label=<name>` (ADR-0010 §4; ADR-0015 decision 9):
    /// stamps the owning construct's name on `obj`. Board-verified to land even on a
    /// locked container (V-DPRC-3). The name is bounded to the MC's 15-char cap by
    /// ADR-0015 decision 13, so it is never truncated.
    fn stamp_label(&self, obj: &str, label: &ConstructName) -> Result<(), Error> {
        self.run_argv(&set_label_argv(obj, label))?;
        Ok(())
    }

    /// `restool dprc assign <container> --object=<obj> --plugged=1`: plugs `obj` in the
    /// container it was created in — `container` is the explicit child a pool/dpni create
    /// carried, else the shim's own root. A child-targeted create must plug in that child,
    /// not the root (pool-objects task 3.3; DPRC-I3: allocation never crosses a container).
    fn assign_plugged(&self, obj: &str, container: &str) -> Result<(), Error> {
        self.run_argv(&assign_argv(container, obj, None, Some(true)))?;
        Ok(())
    }

    /// Borrows the underlying runner (used by tests to inspect issued commands).
    pub fn runner(&self) -> &R {
        &self.runner
    }

    /// Forces a bus rescan; issued after every mutation (design recipe).
    fn sync(&self) -> Result<(), Error> {
        self.run_verb(&SYNC_ARGV)?;
        Ok(())
    }

    /// [`Self::run_verb`] over an owned argv, as the shared builders render it.
    fn run_argv(&self, argv: &[String]) -> Result<String, Error> {
        let arg_refs: Vec<&str> = argv.iter().map(String::as_str).collect();
        self.run_verb(&arg_refs)
    }

    /// The single exit every [`McControl`] verb funnels through: it runs one restool
    /// invocation and classifies a refusal into a typed [`Error`] (design D4, bead dpaa2-controlplane-cd3). This is
    /// the ONLY place the shim reads the raw [`Runner`]; [`Runner::run`] stays raw
    /// transport and no verb calls it directly, so a new verb author inherits one error
    /// path, not a choice between two (review M10; PASS3-F7).
    ///
    /// On a non-zero exit the shim reports the *shape* restool returned, never a bare
    /// string: an MC firmware refusal carries a status token (`(0x…)`,
    /// `docs/baseline/dprc.md` unknown-register #3) and surfaces as [`Error::McStatus`]
    /// with the raw byte for the core to judge; a restool client-side guard fires
    /// before any MC command and so carries no status, surfacing as
    /// [`Error::RestoolGuard`] with the verbatim message (DPRC-I3). Signal death
    /// (`code: None`, [`RunOutcome`](crate::runner::RunOutcome)) is neither refusal — it
    /// is a transport failure, reported [`Error::Backend`] (review M10; PASS3-F8). The
    /// adapter reports; classifying *which* refusal a status means lives core-side
    /// (`dprc::Refusal`/`dprc_plan::attribute_mc`).
    ///
    /// One token-less guard is retried, and only one: a restool client-side `open()`
    /// failure on the root portal. The kernel admits a single opener of `/dev/dprc.N` at
    /// a time, so a concurrent restool (any operator command during a converge) fails at
    /// `open()` with no MC command issued (V-CONC-1 rev 1; ADR-0006 single-writer). Retry
    /// is sound *here and only here* — the command never reached the MC, so there is no
    /// double-create hazard — so the shim re-runs the identical verb after a short backoff
    /// up to [`PORTAL_OPEN_ATTEMPTS`](crate::retry::PORTAL_OPEN_ATTEMPTS), then gives up with the distinct [`Error::PortalBusy`]
    /// (portal busy, never a fabricated verdict). Retry policy lives in `dpaa2-mc`, not the
    /// policy-free HAL (ADR-0018). Every other token-less guard — the plugged-move pre-check
    /// (DPRC-I3) — stays a hard, un-retried [`Error::RestoolGuard`]; an [`Error::McStatus`]
    /// is never retried (a status means a command DID reach the MC).
    fn run_verb(&self, args: &[&str]) -> Result<String, Error> {
        self.run_verb_into(args, &mut Vec::new())
    }

    /// [`Self::run_verb`], keeping every attempt's raw run in `evidence` so the wire
    /// primitives surface restool's own text beside the typed outcome
    /// (mc-portal-backend design D16).
    pub(crate) fn run_verb_into(
        &self,
        args: &[&str],
        evidence: &mut Vec<Evidence>,
    ) -> Result<String, Error> {
        let (typed, attempts) = SharedBounds.run(
            || {
                let out = self.runner.run_capture(args)?;
                evidence.push(Evidence::Restool(RestoolInvocation {
                    argv: owned(args),
                    stdout: out.stdout.clone(),
                    stderr: out.stderr.clone(),
                    code: out.code,
                }));
                typed_run(args, &out)
            },
            // A token-less `open()` failure is the single-opener collision (V-CONC-1); retry it, nothing else.
            |typed| matches!(typed, Err(Error::PortalBusy { .. })),
        );
        match typed {
            Err(Error::PortalBusy { detail, .. }) => Err(Error::PortalBusy { attempts, detail }),
            typed => typed,
        }
    }
}

/// Types one restool run as the shim reads it: a clean exit is its stdout, an MC status
/// line is the firmware's refusal, restool's `open()` collision is the busy give-up of this
/// one run (the shim's retry reports its own count), and
/// any other diagnostic is restool's own guard. The single parse both the shim and the
/// refusal-equivalence reading of restool evidence use (mc-portal-backend design D14).
///
/// # Errors
/// Returns the typed refusal of a run that did not exit clean.
pub fn typed_run(args: &[&str], out: &RunOutcome) -> Result<String, Error> {
    if out.code == Some(0) {
        return Ok(out.stdout.clone());
    }
    // No exit code means a signal killed restool: transport failure, not a refusal (review M10; PASS3-F8).
    if out.code.is_none() {
        return Err(Error::Backend(format!(
            "restool {} died by signal: {}",
            args.join(" "),
            out.stderr.trim()
        )));
    }
    // restool prints its diagnostic to stderr; fall back to stdout if empty.
    let diag = if out.stderr.trim().is_empty() {
        out.stdout.as_str()
    } else {
        out.stderr.as_str()
    };
    if let Some(status) = parse::parse_mc_status(diag) {
        return Err(Error::McStatus { status });
    }
    let detail = diag.trim().to_owned();
    if detail.contains(PORTAL_OPEN_FAILURE) {
        return Err(Error::PortalBusy {
            attempts: 1,
            detail,
        });
    }
    Err(Error::RestoolGuard { detail })
}

impl<R: Runner> RestoolMc<R> {
    /// Assembles one child container's observation from its own scoped `dprc info`
    /// (options) and `dprc show` (residents) reads, given the `label` the root's rows
    /// carry — the only place a child's label is visible (dpni-typestate task 4.2). Shared
    /// by the enumerate verb and the scoped `observe_container` so both render one shape.
    fn observe_child(
        &self,
        num: u32,
        label: ConstructName,
    ) -> Result<dprc_plan::ObservedContainer, Error> {
        let obj = format!("dprc.{num}");

        let info = self.run_verb(&["dprc", "info", &obj])?;
        let options = parse::parse_dprc_info(&info)
            .ok_or_else(|| Error::Parse(format!("no dprc options in `dprc info {obj}`")))?;

        let child_show = self.run_verb(&["dprc", "show", &obj])?;
        let mut residents = BTreeMap::new();
        for r in parse::parse_dprc_rows(&child_show) {
            // Grandchild DPRCs are containers, not residents (skipped); origin is unobservable through restool, so None, keyed by ObjectRef so families never collide (review M2/M1; PASS3-F2/F14).
            if r.family == Family::Dprc {
                continue;
            }
            residents.insert(
                ObjectRef::new(r.family, r.num),
                dprc::ObservedResident {
                    origin: None,
                    plugged: r.plugged,
                },
            );
        }

        let state = dprc::ContainerState::classify(&residents);
        Ok(dprc_plan::ObservedContainer {
            state,
            options,
            label,
            placement: Container::Root,
            residents,
        })
    }

    /// The queue count a create carries — the compiled `num_queues`, or the host-derived
    /// fallback (`self.queues`) when it is 0: the unsized port-only projection
    /// (dpni-typestate task 4.1; synthesis L2/B3).
    fn effective_queues(&self, cfg: &DpniCfg) -> usize {
        if cfg.num_queues.get() == 0 {
            self.queues
        } else {
            usize::from(cfg.num_queues.get())
        }
    }

    /// The dpni create argv for `cfg` in `container`, as `create_dpni` renders it in the
    /// shim's own container and `create_dpni_in` in any other (ruling R6 on bead
    /// dpaa2-controlplane-teb.8: restool resolves an unsized block from its own host default).
    pub(crate) fn dpni_create_argv(&self, cfg: &DpniCfg, container: DprcId) -> Vec<String> {
        let mut argv = dpni_create_args(cfg, self.effective_queues(cfg));
        if container.to_string() != self.container {
            argv.push(format!("--container={container}"));
        }
        argv
    }
}

/// The dpseci portal-read paths (dpseci-typestate task 3.2; bead dpaa2-controlplane-lbk.7).
///
/// These ride as inherent methods: the privileged MC-portal reads have no [`McControl`] verb
/// of their own — they are assembled into [`observe_dpseci`](McControl::observe_dpseci), the
/// census's observed half. The create/destroy convergence verbs are now full [`McControl`]
/// methods (dpseci-typestate task 3.3), below in the trait impl.
impl<R: Runner> RestoolMc<R> {
    /// Reads a dpseci's attributes over the `/dev/dprc.N` MC portal (`dpaa2_hal::core::portal`,
    /// ADR-0021): Open → `GetAttributes` → Close, returning the typed attributes or the typed
    /// [`DpseciReadout::Unobservable`] when the portal is unavailable this run
    /// (dpseci-typestate task 3.2). `portal` is the container whose `/dev` device node carries
    /// the read; callers must pass the shim's root container, never a child — a VFIO-bound
    /// child has no host device node, so a child-addressed read opens nothing and types
    /// `Unobservable` (dpseci-typestate design D5; witnessed V-DPSECI-3 rev 1 sitting). The
    /// read yields the options mask observable restool `info` cannot give (DPSECI-I3).
    ///
    /// # Errors
    /// Returns [`Error::Backend`] on an MC refusal over an open portal or an unexpected
    /// transport failure; portal *unavailability* (missing node / permission denied) is the
    /// typed unobservable outcome, never an error (dpseci-typestate design D5).
    pub fn read_dpseci_attributes(
        &self,
        portal: DprcId,
        dpseci_id: u32,
    ) -> Result<DpseciReadout, Error> {
        read_dpseci_over_portal(format!("/dev/dprc.{}", portal.into_inner()), dpseci_id)
    }

    /// The portal the privileged dpseci read must ride: the shim's own root container.
    /// An id-addressed `DPSECI_OPEN` is
    /// container-agnostic, and only the root node (`/dev/dprc.1` by default) is guaranteed
    /// present on the host — a VFIO-bound child's node is not — so the read is routed here
    /// rather than over the object's own container (dpseci-typestate design D5; witnessed
    /// V-DPSECI-3 rev 1 sitting).
    fn root_portal(&self) -> DprcId {
        self.root
    }

    /// `restool dpseci info dpseci.N` through the one `run_verb` funnel, parsed into the
    /// queue counts and per-queue tx priorities (dpseci-typestate task 4.1; the `observe`
    /// `dpni info`/`dpmac info` precedent). This is the restool-witnessable half of the
    /// status detail row; the options mask is *not* here, by law — restool `info` discards it
    /// (DPSECI-I3), so the mask observable rides [`Self::read_dpseci_attributes`], and
    /// [`RawDpseciInfo`](parse::RawDpseciInfo) carries no field for it.
    ///
    /// # Errors
    /// Returns [`Error::McStatus`]/[`Error::RestoolGuard`] on a refusal, or [`Error::Backend`]
    /// on a dead spawn — the one `run_verb` error path.
    pub fn observe_dpseci_info(&self, dpseci: &ObjectRef) -> Result<parse::RawDpseciInfo, Error> {
        let out = self.run_verb(&["dpseci", "info", &dpseci.to_string()])?;
        Ok(parse::parse_dpseci_info(&out))
    }

    /// `restool dpsw info dpsw.N` through the one `run_verb` funnel, returning the raw parse
    /// carrier verbatim (dpsw-typestate task 4.1; the `observe_dpseci_info` precedent). This
    /// drives the info verb only; the typed [`DpswDetail`] assembly — decoded attributes,
    /// options, the per-interface block — is dpsw-typestate task 4.2's job
    /// ([`RawDpswInfo`](parse::RawDpswInfo) carries the raw lines that parse consumes).
    ///
    /// # Errors
    /// Returns [`Error::McStatus`]/[`Error::RestoolGuard`] on a refusal, or [`Error::Backend`]
    /// on a dead spawn — the one `run_verb` error path (a dead/aborting spawn is a typed
    /// observation failure, never inherited partial state; mc-backend spec).
    pub fn observe_dpsw_info(&self, dpsw: &ObjectRef) -> Result<parse::RawDpswInfo, Error> {
        let out = self.run_verb(&["dpsw", "info", &dpsw.to_string()])?;
        Ok(parse::parse_dpsw_info(&out))
    }

    /// `restool dpdmux info dpdmux.N` through the one `run_verb` funnel, returning the raw
    /// parse carrier verbatim (dpdmux-typestate task 5.1; the `observe_dpsw_info` precedent).
    /// This drives the info verb only; the typed [`DpdmuxDetail`] assembly is
    /// `assemble_dpdmux_detail`, reached through [`observe_dpdmux`](McControl::observe_dpdmux)
    /// ([`RawDpdmuxInfo`](parse::RawDpdmuxInfo) carries the raw lines that assembly consumes).
    ///
    /// # Errors
    /// Returns [`Error::McStatus`]/[`Error::RestoolGuard`] on a refusal, or [`Error::Backend`]
    /// on a dead spawn — the one `run_verb` error path.
    pub fn observe_dpdmux_info(&self, dpdmux: &ObjectRef) -> Result<parse::RawDpdmuxInfo, Error> {
        let out = self.run_verb(&["dpdmux", "info", &dpdmux.to_string()])?;
        Ok(parse::parse_dpdmux_info(&out))
    }

    /// `restool dpci info dpci.N` through the one `run_verb` funnel: the one spawn the three
    /// dpci probes project (tier-c-families design D8).
    ///
    /// # Errors
    /// The `run_verb` errors of [`Self::observe_dpdmux_info`].
    pub fn observe_dpci_info(&self, dpci: &ObjectRef) -> Result<parse::RawDpciInfo, Error> {
        let out = self.run_verb(&["dpci", "info", &dpci.to_string()])?;
        Ok(parse::parse_dpci_info(&out))
    }

    /// `restool dpdcei info dpdcei.N` through the one `run_verb` funnel.
    ///
    /// # Errors
    /// The `run_verb` errors of [`Self::observe_dpdmux_info`].
    pub fn observe_dpdcei_info(&self, dpdcei: &ObjectRef) -> Result<DpdceiAttributes, Error> {
        let out = self.run_verb(&["dpdcei", "info", &dpdcei.to_string()])?;
        Ok(parse::parse_dpdcei_info(&out))
    }

    /// `restool dpdmai info dpdmai.N` through the one `run_verb` funnel.
    ///
    /// # Errors
    /// The `run_verb` errors of [`Self::observe_dpdmux_info`].
    pub fn observe_dpdmai_info(&self, dpdmai: &ObjectRef) -> Result<DpdmaiAttributes, Error> {
        let out = self.run_verb(&["dpdmai", "info", &dpdmai.to_string()])?;
        Ok(parse::parse_dpdmai_info(&out))
    }

    /// `restool dprtc info dprtc.N` through the one `run_verb` funnel.
    ///
    /// # Errors
    /// The `run_verb` errors of [`Self::observe_dpdmux_info`].
    pub fn observe_dprtc_info(&self, dprtc: &ObjectRef) -> Result<DprtcAttributes, Error> {
        let out = self.run_verb(&["dprtc", "info", &dprtc.to_string()])?;
        Ok(parse::parse_dprtc_info(&out))
    }
}

/// restool carries no frames the backend can see, so every drain is empty (ADR-0027).
impl<R: Runner> CaptureSource for RestoolMc<R> {
    fn drain_captures(&self) -> Vec<Capture> {
        Vec::new()
    }
}

impl<R: Runner> McControl for RestoolMc<R> {
    fn root(&self) -> DprcId {
        self.root
    }

    fn observe(&self) -> Result<ObservedTopology, Error> {
        let show = self.run_verb(&["dprc", "show", &self.container])?;
        let (dpni_ids, dpmac_ids) = parse::parse_dprc_show(&show);

        // The label column is the identity seam the matcher leans on (ADR-0015
        // decisions 9-10, 13). It rides on the `dprc show` row, not `dpni info`, so
        // map dpni id -> label from the rows already read; an empty label is drift.
        let labels: BTreeMap<DpniId, ConstructName> = parse::parse_dprc_rows(&show)
            .into_iter()
            .filter(|r| r.family == Family::Dpni && !r.label.is_empty())
            .map(|r| (DpniId::from(r.num), r.label))
            .collect();

        let mut dpnis = Vec::with_capacity(dpni_ids.len());
        for id in dpni_ids {
            let obj = id.to_string();
            let info = parse::parse_dpni_info(&self.run_verb(&["dpni", "info", &obj])?);
            dpnis.push(ObservedDpni {
                id,
                label: labels.get(&id).cloned(),
                connected_to: info.endpoint,
                mac: info.mac,
                // netdev is a kernel concern; the shell enriches it via KernelControl.
                netdev: None,
                attributes: BTreeMap::new(),
                // `None` (honest gap) when the attr block was absent or carried an unnamed
                // bit (dpni-typestate task 4.1; design D4).
                cfg_observation: info.attr.as_ref().and_then(map_dpni_observation),
            });
        }

        let mut dpmacs = Vec::with_capacity(dpmac_ids.len());
        for id in dpmac_ids {
            let obj = id.to_string();
            let info = parse::parse_dpmac_info(&self.run_verb(&["dpmac", "info", &obj])?);
            dpmacs.push(ObservedDpmac {
                id,
                link_type: info.link_type,
                mac: info.mac,
            });
        }

        Ok(ObservedTopology { dpnis, dpmacs })
    }

    fn observe_containers(&self) -> Result<BTreeMap<DprcId, dprc_plan::ObservedContainer>, Error> {
        // One root `dprc show` (DPRC-I6: re-query, never trust `sync`); each `dprc.N` row carries the child label, and the per-child assembly is shared with the scoped `observe_container` (dpni-typestate task 4.2).
        let show = self.run_verb(&["dprc", "show", &self.container])?;
        let mut containers = BTreeMap::new();
        for row in parse::parse_dprc_rows(&show) {
            if row.family != Family::Dprc {
                continue;
            }
            containers.insert(
                DprcId::from(row.num),
                self.observe_child(row.num, row.label)?,
            );
        }
        Ok(containers)
    }

    fn observe_container(&self, id: DprcId) -> Result<Option<dprc_plan::ObservedContainer>, Error> {
        // A child's label lives only on the ROOT's rows (dpni-typestate task 4.2), so one root show recovers it and doubles as the honest-absence signal.
        // An id with no `dprc.N` child row is not a child of the root -> `Ok(None)`, no per-child spawn; a present id then reads only its own `dprc info`/`dprc show`, never the 1+2N per-child rescan (dpni-typestate design D5).
        let show = self.run_verb(&["dprc", "show", &self.container])?;
        let Some(row) = parse::parse_dprc_rows(&show)
            .into_iter()
            .find(|r| r.family == Family::Dprc && DprcId::from(r.num) == id)
        else {
            return Ok(None);
        };
        Ok(Some(self.observe_child(row.num, row.label)?))
    }

    fn read_inventory(&self) -> Result<Inventory, Error> {
        // One `dprc show`, read as rows so the label column (ADR-0010 Consequences)
        // feeds both the label map and each dpmac's availability.
        let show = self.run_verb(&["dprc", "show", &self.container])?;
        let rows = parse::parse_dprc_rows(&show);

        // The backend reports, it never judges (ADR-0010 §4 as refined by ADR-0015):
        // ownership is decided against the declared-name set on the api side, not by a
        // fixed tag here. Every non-dpmac row reports its raw label verbatim (empty
        // string included) — our own objects are no longer filtered out, because there
        // is no self-tag to recognize them by. Dpmacs are excluded: they are DPC-born
        // hardware anchors with no label of their own, and their availability is
        // derived below from the dpni they anchor.
        let mut labels = BTreeMap::new();
        for row in &rows {
            if row.family == Family::Dpmac {
                continue;
            }
            // `Inventory.labels` (dpaa2-api) keys raw String labels; cross the
            // ConstructName back to its string at this boundary.
            labels.insert((row.family, row.num), row.label.as_str().to_owned());
        }

        let mut dpmacs = BTreeMap::new();
        for row in &rows {
            if row.family != Family::Dpmac {
                continue;
            }
            let id = DpmacId::from(row.num);
            let raw =
                parse::parse_dpmac_offer(&self.run_verb(&["dpmac", "info", &id.to_string()])?);
            dpmacs.insert(id, dpmac_offer(id, &raw, &labels)?);
        }

        // Ceilings: the MC-level resource listing, mapped per ADR-0011's policy.
        let res = self.run_verb(&["dprc", "show", MC_GLOBAL, "--resources"])?;
        let pools = parse::parse_resources(&res);
        let ceilings = DERIVED_FAMILIES
            .iter()
            .map(|&f| (f, ceiling_of(f, &pools)))
            .collect();

        Ok(Inventory {
            // ADR-0012: the kernel dataplane draws one dpio per online CPU; the crate
            // already sizes its pools by this count.
            cpus: u32::try_from(self.cores).unwrap_or(u32::MAX),
            dpmacs,
            // ADR-0010 §4 closes design D2's GAP: DPL ownership *is* observable — the
            // label column of `dprc show` is the signal. The raw column is reported
            // verbatim; the api side judges each label against the declared-name set
            // (empty ⇒ "dpl", a declared name ⇒ ours, anything else ⇒ that owner).
            labels,
            ceilings,
        })
    }

    /// Reads `restool --mc-version`, whose one line is `MC firmware version: %u.%u.%u`
    /// (`print_mc_version` in `restool/restool.c`).
    fn firmware_version(&self) -> Result<McFirmwareVersion, Error> {
        let out = self.run_verb(&["--mc-version"])?;
        let version = out.trim().strip_prefix("MC firmware version: ");
        let mut numbers = version
            .unwrap_or_default()
            .split('.')
            .map(str::parse::<u32>);
        match (
            numbers.next(),
            numbers.next(),
            numbers.next(),
            numbers.next(),
        ) {
            (Some(Ok(major)), Some(Ok(minor)), Some(Ok(revision)), None) => Ok(McFirmwareVersion {
                major,
                minor,
                revision,
            }),
            _ => Err(Error::Parse(format!(
                "no MC firmware version in `{}`",
                out.trim()
            ))),
        }
    }

    fn observe_dpmac(&self, dpmac: DpmacId) -> Result<DpmacObservation, Error> {
        // One spawn per dpmac; restool's assert(false) abort on an out-of-enum value is a signal death `run_verb` reports as `Error::Backend`, so no partial state is ever parsed from a dead stdout (dpmac-typestate design D4; docs/baseline/dpmac.md "Silent-failure notes").
        let out = self.run_verb(&["dpmac", "info", &dpmac.to_string()])?;
        let raw = parse::parse_dpmac_observation(&out);
        // DPMAC-I3: the witnessable attribute subset must be complete; a missing line is an honest parse gap, never an invented value (the read_inventory precedent).
        let (Some(eth_if), Some(link_token), Some(mac), Some(max_rate)) = (
            raw.eth_if.as_deref(),
            raw.link_type.as_deref(),
            raw.mac,
            raw.max_rate,
        ) else {
            return Err(Error::Parse(format!(
                "dpmac info {dpmac}: missing eth_if/link_type/mac/max_rate"
            )));
        };
        // The link-type token table is single-sourced in `parse` (review MERGED-6a); the
        // observation reads its `observed` projection, `None` for a token with no typed home.
        let Some(link_type) = parse::dpmac_link_type(link_token).and_then(|e| e.observed) else {
            return Err(Error::Parse(format!(
                "dpmac info {dpmac}: link type `{link_token}` outside the typed vocabulary"
            )));
        };
        let max_rate = u32::try_from(max_rate).map_err(|_| {
            Error::Parse(format!(
                "dpmac info {dpmac}: max_rate {max_rate} out of range"
            ))
        })?;
        Ok(DpmacObservation {
            eth_if: map_dpmac_eth_if(eth_if),
            link_type,
            mac,
            max_rate,
            counters: classify_dpmac_counters(&raw.counters),
        })
    }

    fn observe_dpseci(&self, _container: DprcId, dpseci: ObjectRef) -> Result<DpseciDetail, Error> {
        // Portal half rides `root_portal`, never the passed container; `_container` is kept
        // as the #10 (mc-portal-backend) seam.
        let info = self.observe_dpseci_info(&dpseci)?;
        let portal = match self.read_dpseci_attributes(self.root_portal(), dpseci.ordinal())? {
            DpseciReadout::Observed(obs) => DpseciPortalReadout::Observed {
                options: obs.options,
                api_major: obs.api_major,
                api_minor: obs.api_minor,
            },
            DpseciReadout::Unobservable { reason } => DpseciPortalReadout::Unobservable { reason },
        };
        Ok(DpseciDetail {
            num_tx_queues: info.num_tx_queues,
            num_rx_queues: info.num_rx_queues,
            tx_priorities: info.tx_priorities,
            portal,
        })
    }

    fn create_dpni(&self, label: &ConstructName, cfg: &DpniCfg) -> Result<DpniId, Error> {
        // The compiled block is rendered verbatim (dpni-typestate task 4.1). `root_container`
        // does not retarget the container here — the shim already operates in its own
        // (dpni-typestate design D1); placement is the assign/move tile's concern.
        let queues = self.effective_queues(cfg);
        // Probe-time companions come from the pool construct's root pool (pool-objects design D9).
        let create_args = dpni_create_args(cfg, queues);
        let arg_refs: Vec<&str> = create_args.iter().map(String::as_str).collect();
        let out = self.run_verb(&arg_refs)?;
        let id = parse::parse_dpni_object_id(&out)
            .ok_or_else(|| Error::Parse(format!("could not parse created dpni id from `{out}`")))?;
        self.stamp_label(&id.to_string(), label)?;
        Ok(id)
        // The DPNI is plugged (triggering the driver probe) in `connect()`, after
        // any actuate-mode `set_mac` — matching the design recipe's ordering.
    }

    fn create_dpni_in(
        &self,
        container: DprcId,
        cfg: &DpniCfg,
        label: &ConstructName,
    ) -> Result<DpniId, Error> {
        let queues = self.effective_queues(cfg);
        let mut create_args = dpni_create_args(cfg, queues);
        create_args.push(format!("--container={container}"));
        let arg_refs: Vec<&str> = create_args.iter().map(String::as_str).collect();
        let out = self.run_verb(&arg_refs)?;
        let id = parse::parse_dpni_object_id(&out)
            .ok_or_else(|| Error::Parse(format!("could not parse created dpni id from `{out}`")))?;
        // Stamp before plug so no read-back window shows the object unlabelled (ADR-0010 §4
        // ABA guard); then plug it in the child, never the root.
        self.stamp_label(&id.to_string(), label)?;
        self.assign_plugged(&id.to_string(), &container.to_string())?;
        Ok(id)
    }

    fn connect(&self, dpni: DpniId, dpmac: DpmacId) -> Result<(), Error> {
        // Plug the DPNI in here, not at create time, so actuate-mode `set_mac`
        // always runs against an unplugged DPNI (design recipe: create -> [set-mac]
        // -> plug+connect -> sync). A root dpni plugs in the shim's own container.
        self.assign_plugged(&dpni.to_string(), &self.container)?;
        self.run_argv(&connect_argv(&self.container, dpni, dpmac))?;
        self.sync()
    }

    fn dprc_connect(&self, ancestor: DprcId, dpni: DpniId, peer: ObjectRef) -> Result<(), Error> {
        self.run_argv(&connect_argv(ancestor, dpni, peer))?;
        self.sync()
    }

    fn dprc_get_connection(&self, dpni: DpniId) -> Result<Option<ObjectRef>, Error> {
        let out = self.run_verb(&["dpni", "info", &dpni.to_string()])?;
        Ok(parse::parse_dpni_endpoint(&out))
    }

    fn dpni_get_link_state(&self, dpni: DpniId) -> Result<LinkState, Error> {
        // The `link status:` line, NOT the endpoint line's `link is up` suffix (connection state).
        let out = self.run_verb(&["dpni", "info", &dpni.to_string()])?;
        parse::parse_dpni_link_state(&out)
            .ok_or_else(|| Error::Parse(format!("no `link status:` line in `{out}`")))
    }

    fn set_mac(&self, dpni: DpniId, mac: dpaa2_api::core::model::MacAddr) -> Result<(), Error> {
        // MAC actuation uses `dpni update --mac-addr` (as `ls-addni` does). Phase 1
        // defaults to assert mode, so this is reached only when a port opts into
        // actuate; it always runs before the DPNI is plugged, since plugging is now
        // deferred to `connect()`.
        self.run_argv(&set_mac_argv(dpni, mac))?;
        self.sync()
    }

    fn set_label(&self, dpni: DpniId, label: &ConstructName) -> Result<(), Error> {
        // `dprc set-label dpni.N --label=<name>`, decision 9's repair verb (ADR-0015):
        // rewrites the construct name as the object's MC label to repair drift or
        // realize a rename on a standing object. The create path already stamps the
        // name via [`Self::stamp_label`]; this is the level-triggered repair.
        self.stamp_label(&dpni.to_string(), label)?;
        self.sync()
    }

    /// Alone among the mutating verbs, disconnect does NOT post-sync: a post-disconnect
    /// sync invites the standalone dpmac driver onto a transiently endpoint-free wired
    /// port — the churn window behind the phylink UAF (V-DPSW-5 rev 5, bead
    /// dpaa2-controlplane-dbf.19; `docs/upstream/phylink-dpni-churn-crash.md`). The sever
    /// reaches the kernel's bus view through the next mutation's sync (a connect, unplug,
    /// or destroy always follows a disconnect in an engine pass), or at latest the next
    /// level-triggered apply; the engine's own read-back is MC-direct via restool, never
    /// the kernel bus.
    fn dprc_disconnect(&self, ancestor: DprcId, dpni: DpniId) -> Result<(), Error> {
        // Renders the passed ancestor, not self.container (ancestor-explicit).
        self.run_argv(&disconnect_argv(ancestor, dpni))?;
        Ok(())
    }

    fn destroy(&self, dpni: DpniId) -> Result<(), Error> {
        self.run_argv(&destroy_argv(Family::Dpni, dpni))?;
        self.sync()
    }

    fn dprc_create(
        &self,
        parent: DprcId,
        options: dprc::Options,
        label: &ConstructName,
    ) -> Result<DprcId, Error> {
        // `dprc create <parent> [--options] --label=<name>`. The default mask omits
        // `--options` (DPRC-I4). No plug follows: a created DPRC reads back unplugged
        // and restool cannot plug a DPRC (V-POOL-1 rev 2), so the create is the whole
        // mutation. The created id is read straight back from restool's echo, the
        // handle the caller re-observes by (DPRC-I6: re-observe, never trust `sync`).
        let parent = parent.to_string();
        let label = format!("--label={label}");
        let options = render_options(options);
        let mut args: Vec<&str> = vec!["dprc", "create", &parent];
        if let Some(opt) = options.as_deref() {
            args.push(opt);
        }
        args.push(&label);
        let out = self.run_verb(&args)?;
        parse::parse_dprc_id(&out)
            .ok_or_else(|| Error::Parse(format!("no container id in `{}`", out.trim())))
    }

    fn dprc_destroy(&self, container: DprcId) -> Result<(), Error> {
        self.run_argv(&destroy_argv(Family::Dprc, container))?;
        Ok(())
    }

    fn dprc_assign(
        &self,
        container: DprcId,
        object: ObjectRef,
        child: Option<DprcId>,
        plugged: Option<bool>,
    ) -> Result<(), Error> {
        // One `dprc assign` bears both faces: `--child` re-parents, `--plugged` sets
        // driver-binding. A plugged object cannot be moved — restool refuses that
        // client-side (DPRC-I3), surfaced by `run_verb` as `Error::RestoolGuard`.
        self.run_argv(&assign_argv(container, object, child, plugged))?;
        Ok(())
    }

    fn dprc_unassign(&self, parent: DprcId, child: DprcId, object: ObjectRef) -> Result<(), Error> {
        self.run_argv(&unassign_argv(parent, child, object))?;
        Ok(())
    }

    fn dprc_set_label(&self, container: DprcId, label: &ConstructName) -> Result<(), Error> {
        self.run_verb(&[
            "dprc",
            "set-label",
            &container.to_string(),
            &format!("--label={label}"),
        ])?;
        Ok(())
    }

    fn dprc_set_locked(&self, child: DprcId, locked: bool) -> Result<(), Error> {
        self.run_argv(&set_locked_argv(child, locked))?;
        Ok(())
    }

    fn dpbp_create(
        &self,
        container: Option<DprcId>,
        label: &ConstructName,
    ) -> Result<ObjectRef, Error> {
        // dpbp has zero create options (`docs/baseline/dpbp.md` "Option inventory": the
        // `dpbp_cfg.options` placeholder is discarded by the flib) — only `--container`.
        // The verb row's acts run one restool command each.
        let verb = LegacyDpbpCreate::new(container.unwrap_or(self.root), label);
        Ok(verbs::issue(verb, |act| {
            self.actuate(act.as_command()?).outcome?
        })?)
    }

    fn dpmcp_create(
        &self,
        container: Option<DprcId>,
        label: &ConstructName,
    ) -> Result<ObjectRef, Error> {
        // dpmcp takes no create option the reconciler sets (`docs/baseline/dpmcp.md`
        // "Option inventory"): its one option token and pool-assigned portal id are left
        // at restool defaults, so the create is bare but for `--container`.
        let argv = script_create_argv(Family::Dpmcp, &[], self.container_name(container));
        let arg_refs: Vec<&str> = argv.iter().map(String::as_str).collect();
        self.pool_create(Family::Dpmcp, &arg_refs, label, container)
    }

    fn dpcon_create(
        &self,
        container: Option<DprcId>,
        priorities: Priorities,
        label: &ConstructName,
    ) -> Result<ObjectRef, Error> {
        // `--num-priorities` is dpcon's sole create option (`docs/baseline/dpcon.md`
        // "Option inventory": 1–8, default 2), rendered ahead of `--container` as the
        // dprc-script recipe does.
        let prio = format!("--num-priorities={}", priorities.get());
        let argv = script_create_argv(Family::Dpcon, &[&prio], self.container_name(container));
        let arg_refs: Vec<&str> = argv.iter().map(String::as_str).collect();
        self.pool_create(Family::Dpcon, &arg_refs, label, container)
    }

    fn dpio_create(
        &self,
        container: Option<DprcId>,
        cfg: DpioCfg,
        label: &ConstructName,
    ) -> Result<ObjectRef, Error> {
        let argv = dpio_create_argv(cfg, self.container_name(container));
        let arg_refs: Vec<&str> = argv.iter().map(String::as_str).collect();
        self.pool_create(Family::Dpio, &arg_refs, label, container)
    }

    fn pool_destroy(&self, object: &ObjectRef) -> Result<(), Error> {
        // `<family> destroy <obj>` then a bus `sync`, mirroring the dpni `destroy`
        // precedent (the family is a projection of the ref, ADR-0010). One verb serves all
        // four pool families — a pool object is anonymous, so the family on the ref is the
        // only per-family datum destroy needs (pool-objects design D2). A driver-bound
        // object bounces as a typed `McStatus` through `run_verb` (the free-only shrink
        // backstop; `docs/baseline/dpbp.md`).
        self.run_argv(&destroy_argv(object.family(), object))?;
        self.sync()
    }

    // Renders the typed `DpseciCfg` verbatim via `dpseci_create_args`; re-observation is the
    // convergence oracle, the exit code never the verdict (`docs/baseline/dpseci.md`).
    fn create_dpseci_in(
        &self,
        container: Option<DprcId>,
        cfg: &DpseciCfg,
        label: &ConstructName,
    ) -> Result<ObjectRef, Error> {
        let args = dpseci_create_args(cfg, &self.container_name(container));
        let arg_refs: Vec<&str> = args.iter().map(String::as_str).collect();
        self.pool_create(Family::Dpseci, &arg_refs, label, container)
    }

    // Verifies destruction by re-observing presence, not the exit code: a child-container destroy
    // can report success while the object survives (`docs/baseline/dpseci.md` "Silent-failure notes").
    fn destroy_dpseci(&self, container: Option<DprcId>, dpseci: &ObjectRef) -> Result<(), Error> {
        self.run_argv(&destroy_argv(Family::Dpseci, dpseci))?;
        self.sync()?;
        let show = self.run_verb(&["dprc", "show", &self.container_name(container)])?;
        let survived = parse::parse_dprc_rows(&show)
            .into_iter()
            .any(|r| r.family == Family::Dpseci && r.num == dpseci.ordinal());
        if survived {
            return Err(Error::Backend(format!(
                "dpseci destroy reported success but {dpseci} is still present \
                 (silent child-container destroy, docs/baseline/dpseci.md)"
            )));
        }
        Ok(())
    }

    // Drives one `dpsw info` spawn and assembles the typed detail (dpsw-typestate task 4.2). A
    // dead/aborting spawn is a typed observation failure through `observe_dpsw_info`, never
    // inherited partial state (mirrors `observe_dpseci`). `_container` is kept as the #10
    // (mc-portal-backend) seam; the restool read is id-addressed.
    fn observe_dpsw(&self, _container: DprcId, dpsw: ObjectRef) -> Result<DpswDetail, Error> {
        let info = self.observe_dpsw_info(&dpsw)?;
        Ok(assemble_dpsw_detail(&info))
    }

    // Renders the typed `DpswCfg` verbatim via `build_dpsw_create_args`; re-observation is the
    // convergence oracle, the exit code never the verdict (`docs/baseline/dpsw.md`).
    // Plugging is NOT this verb's job: it creates and stamps the create-time label (ADR-0015 law),
    // and the reconciler plugs last after the port connects (`docs/baseline/dpsw.md` "Lifecycle
    // ordering"; plan surface `PlugSwitch`; bead dpaa2-controlplane-dbf.22).
    fn create_dpsw_in(
        &self,
        container: Option<DprcId>,
        cfg: &DpswCfg,
        label: &ConstructName,
    ) -> Result<ObjectRef, Error> {
        let args = build_dpsw_create_args(cfg, &self.container_name(container));
        let arg_refs: Vec<&str> = args.iter().map(String::as_str).collect();
        let out = self.run_verb(&arg_refs)?;
        let obj = parse::parse_object_ref(&out)
            .ok_or_else(|| Error::Parse(format!("no object id in `{}`", out.trim())))?
            .to_owned();
        self.stamp_label(&obj, label)?;
        let ordinal = obj
            .rsplit_once('.')
            .and_then(|(_, n)| n.parse::<u32>().ok())
            .ok_or_else(|| Error::Parse(format!("no ordinal in created `{obj}`")))?;
        Ok(ObjectRef::new(Family::Dpsw, ordinal))
    }

    // Verifies destruction by re-observing presence, not the exit code: a child-container destroy
    // exits 0 while the object survives (`docs/baseline/dpsw.md` "Silent-failure notes"). Mirrors `destroy_dpseci`.
    fn destroy_dpsw(&self, container: Option<DprcId>, dpsw: &ObjectRef) -> Result<(), Error> {
        self.run_argv(&destroy_argv(Family::Dpsw, dpsw))?;
        self.sync()?;
        let show = self.run_verb(&["dprc", "show", &self.container_name(container)])?;
        let survived = parse::parse_dprc_rows(&show)
            .into_iter()
            .any(|r| r.family == Family::Dpsw && r.num == dpsw.ordinal());
        if survived {
            return Err(Error::Backend(format!(
                "dpsw destroy reported success but {dpsw} is still present \
                 (silent child-container destroy, docs/baseline/dpsw.md)"
            )));
        }
        Ok(())
    }

    // Renders the typed `DpdmuxCfg` via `build_dpdmux_create_args` and stamps the create-time
    // label (ADR-0015 decision 13). Plugging is NOT this verb's job (design D5 (dpdmux-typestate)).
    fn create_dpdmux_in(
        &self,
        container: Option<DprcId>,
        cfg: &DpdmuxCfg,
        label: &ConstructName,
    ) -> Result<ObjectRef, Error> {
        let args = build_dpdmux_create_args(cfg, &self.container_name(container));
        let arg_refs: Vec<&str> = args.iter().map(String::as_str).collect();
        let out = self.run_verb(&arg_refs)?;
        let obj = parse::parse_object_ref(&out)
            .ok_or_else(|| Error::Parse(format!("no object id in `{}`", out.trim())))?
            .to_owned();
        self.stamp_label(&obj, label)?;
        let ordinal = obj
            .rsplit_once('.')
            .and_then(|(_, n)| n.parse::<u32>().ok())
            .ok_or_else(|| Error::Parse(format!("no ordinal in created `{obj}`")))?;
        Ok(ObjectRef::new(Family::Dpdmux, ordinal))
    }

    // Verifies destruction by re-observing presence, not the exit code: a child-container destroy
    // exits 0 while the object survives (DPDMUX-I7; `docs/baseline/dpdmux.md` "Silent-failure notes").
    fn destroy_dpdmux(&self, container: Option<DprcId>, dpdmux: &ObjectRef) -> Result<(), Error> {
        self.run_argv(&destroy_argv(Family::Dpdmux, dpdmux))?;
        self.sync()?;
        let show = self.run_verb(&["dprc", "show", &self.container_name(container)])?;
        let survived = parse::parse_dprc_rows(&show)
            .into_iter()
            .any(|r| r.family == Family::Dpdmux && r.num == dpdmux.ordinal());
        if survived {
            return Err(Error::Backend(format!(
                "dpdmux destroy reported success but {dpdmux} is still present: in a child \
                 container a failed destroy can still report success"
            )));
        }
        Ok(())
    }

    // One `dpdmux info` spawn assembled into the typed detail (dpdmux-typestate task 5.2). A
    // dead/aborting spawn fails through `run_verb`, never partial state; `_container` is the
    // #10 (mc-portal-backend) seam, the restool read is id-addressed.
    fn observe_dpdmux(&self, _container: DprcId, dpdmux: ObjectRef) -> Result<DpdmuxDetail, Error> {
        let info = self.observe_dpdmux_info(&dpdmux)?;
        Ok(assemble_dpdmux_detail(&info))
    }

    // Renders the ADR-0022 sub-indexed switch endpoint `dpsw.N.ifx` on endpoint1 and the peer on
    // endpoint2, issued at the common ancestor — the dpsw sibling of `dprc_connect`. No plug: the
    // reconciler plugs the dpsw last (`docs/baseline/dpsw.md` "Lifecycle ordering").
    fn connect_switch_port(
        &self,
        ancestor: DprcId,
        dpsw: ObjectRef,
        ifx: u32,
        peer: ObjectRef,
    ) -> Result<(), Error> {
        self.run_argv(&connect_argv(
            ancestor,
            Endpoint::new(dpsw, Some(ifx)),
            peer,
        ))?;
        self.sync()
    }

    // The dpdmux sibling of `connect_switch_port`: endpoint1 is `dpdmux.N.ifx` (ADR-0022), issued
    // at the common ancestor. No plug and no disconnect sibling: no dpdmux plan step disconnects
    // (dpdmux-typestate design D3).
    fn connect_demux_port(
        &self,
        ancestor: DprcId,
        dpdmux: ObjectRef,
        ifx: u32,
        peer: ObjectRef,
    ) -> Result<(), Error> {
        self.run_argv(&connect_argv(
            ancestor,
            Endpoint::new(dpdmux, Some(ifx)),
            peer,
        ))?;
        self.sync()
    }

    fn observe_pool(
        &self,
        container: Option<DprcId>,
        family: Family,
    ) -> Result<Vec<ObservedPoolObject>, Error> {
        // One `dprc show <c>` (read-back is the only observation; exit status never is,
        // mc-backend spec). Each `family` row becomes an ObservedPoolObject with its raw
        // label captured verbatim — the empty column stays empty (the DPL sentinel the core
        // judges). The adapter reports; `census_of` judges custody (pool-objects task 3.1;
        // PASS5-F1).
        Ok(self
            .observe_objects(container)?
            .into_iter()
            .filter(|row| row.object.family() == family)
            .collect())
    }

    fn observe_objects(&self, container: Option<DprcId>) -> Result<Vec<ObservedPoolObject>, Error> {
        let show = self.run_verb(&["dprc", "show", &self.container_name(container)])?;
        Ok(parse::parse_dprc_rows(&show)
            .into_iter()
            .map(|r| ObservedPoolObject {
                object: ObjectRef::new(r.family, r.num),
                label: RawLabel::from(r.label.as_str()),
                plugged: r.plugged,
                // Drawn-ness has no `dprc show` column: the shim reports undrawn, the unplug probe discovers the real draw (pool-objects design D10).
                drawn: false,
            })
            .collect())
    }
}

#[cfg(test)]
mod tests {
    use dpaa2_api::contract::fake::FakeBackend;
    use std::cell::RefCell;
    use std::collections::{HashMap, VecDeque};

    use dpaa2_api::core::model::MacAddr;
    use dpaa2_api::families::dpdmux;
    use dpaa2_api::families::dpni::Profile;
    use dpaa2_api::plan::dpdmux::{DemuxFace, observed_face_of as observed_demux_face};

    use crate::retry::PORTAL_OPEN_ATTEMPTS;
    use crate::runner::RunOutcome;

    use super::*;

    /// A [`Runner`] that replays a canned [`RunOutcome`] keyed by the joined argument
    /// line and records every call, so a verb's exact command and a refusal's typed
    /// shape can both be asserted with no board (the transcript-test idiom).
    struct ScriptedRunner {
        outcomes: HashMap<String, RunOutcome>,
        calls: RefCell<Vec<Vec<String>>>,
    }

    /// A success outcome carrying `stdout`.
    fn ok(stdout: &str) -> RunOutcome {
        RunOutcome {
            stdout: stdout.to_owned(),
            stderr: String::new(),
            code: Some(0),
        }
    }

    /// A refusal outcome: non-zero exit with `stderr` (what restool prints on refusal).
    fn refused(stderr: &str) -> RunOutcome {
        RunOutcome {
            stdout: String::new(),
            stderr: stderr.to_owned(),
            code: Some(1),
        }
    }

    impl ScriptedRunner {
        fn new(pairs: Vec<(&str, RunOutcome)>) -> Self {
            Self {
                outcomes: pairs.into_iter().map(|(k, v)| (k.to_owned(), v)).collect(),
                calls: RefCell::new(Vec::new()),
            }
        }

        fn calls(&self) -> Vec<Vec<String>> {
            self.calls.borrow().clone()
        }

        /// A read-only script: each command maps to a success `stdout`. Subsumes the old
        /// `CannedRunner` — a `ScriptedRunner` whose every outcome is `ok()` (review M11; PASS3-F10).
        fn canned(pairs: &[(&str, &str)]) -> Self {
            Self::new(pairs.iter().map(|&(k, v)| (k, ok(v))).collect())
        }
    }

    impl Runner for ScriptedRunner {
        fn run(&self, args: &[&str]) -> Result<String, Error> {
            let out = self.run_capture(args)?;
            if out.code == Some(0) {
                Ok(out.stdout)
            } else {
                Err(Error::Backend(out.stderr))
            }
        }

        fn run_capture(&self, args: &[&str]) -> Result<RunOutcome, Error> {
            self.calls
                .borrow_mut()
                .push(args.iter().map(|s| (*s).to_owned()).collect());
            self.outcomes.get(&args.join(" ")).cloned().ok_or_else(|| {
                Error::Backend(format!("no scripted outcome for `{}`", args.join(" ")))
            })
        }
    }

    /// A [`Runner`] that replays a fixed sequence of outcomes in call order (ignoring the
    /// verb) and records every call, so a retry's attempt-by-attempt shape is scriptable —
    /// the open()-EINVAL recovery path the verb-keyed [`ScriptedRunner`] cannot express
    /// (bead dpaa2-controlplane-f59).
    struct SequencedRunner {
        outcomes: RefCell<VecDeque<RunOutcome>>,
        calls: RefCell<Vec<Vec<String>>>,
    }

    impl SequencedRunner {
        fn new(seq: Vec<RunOutcome>) -> Self {
            Self {
                outcomes: RefCell::new(seq.into_iter().collect()),
                calls: RefCell::new(Vec::new()),
            }
        }

        fn calls(&self) -> Vec<Vec<String>> {
            self.calls.borrow().clone()
        }
    }

    impl Runner for SequencedRunner {
        fn run(&self, args: &[&str]) -> Result<String, Error> {
            let out = self.run_capture(args)?;
            if out.code == Some(0) {
                Ok(out.stdout)
            } else {
                Err(Error::Backend(out.stderr))
            }
        }

        fn run_capture(&self, args: &[&str]) -> Result<RunOutcome, Error> {
            self.calls
                .borrow_mut()
                .push(args.iter().map(|s| (*s).to_owned()).collect());
            self.outcomes
                .borrow_mut()
                .pop_front()
                .ok_or_else(|| Error::Backend("scripted sequence exhausted".to_owned()))
        }
    }

    /// The board's token-less portal-open refusal (V-ROLLBACK-1 rev4g, 2026-10-27): a second
    /// restool collides with the single opener of `/dev/dprc.1` and fails at `open()`.
    fn portal_einval() -> RunOutcome {
        refused("error: open() failed : Invalid argument")
    }

    /// `restool --mc-version` prints one line; it reads back as the three numbers, and a
    /// line of another shape is a parse failure (nested-cli task 4.1).
    // object-mutations task 3.9.1: the shim answers the root it was built with.
    #[test]
    fn root_answers_the_container_the_shim_was_built_with() {
        for root in [DprcId::new(1), DprcId::new(5)] {
            let mc = RestoolMc::with_runner(ScriptedRunner::canned(&[]), root);
            assert_eq!(mc.root(), root);
        }
    }

    #[test]
    fn firmware_version_reads_the_mc_version_line() {
        let runner = ScriptedRunner::canned(&[("--mc-version", "MC firmware version: 10.39.0\n")]);
        let mc = RestoolMc::with_runner(runner, DprcId::new(1));
        assert_eq!(mc.firmware_version().unwrap().to_string(), "10.39.0");
        assert_eq!(mc.runner().calls(), [["--mc-version"]]);

        for line in ["MC firmware version: 10.39\n", "restool v2.4\n"] {
            let runner = ScriptedRunner::canned(&[("--mc-version", line)]);
            let mc = RestoolMc::with_runner(runner, DprcId::new(1));
            assert!(
                matches!(mc.firmware_version(), Err(Error::Parse(_))),
                "{line}"
            );
        }
    }

    /// The fake board answers the firmware this tool is built for.
    #[test]
    fn the_fake_answers_the_built_for_firmware() {
        let fake = dpaa2_api::contract::fake::FakeBackend::new();
        assert_eq!(fake.firmware_version().unwrap(), crate::BUILT_FOR_FIRMWARE);
    }

    // ---- dprc verb surface (dprc-encapsulation task 3.1) ----

    #[test]
    fn dprc_create_returns_child_id_and_reads_back_unplugged() {
        // The create scenario contract: the child's id comes back for re-observation,
        // and the create is the *whole* mutation — no plug follows (a created DPRC is
        // unplugged, V-POOL-1 rev 2). Default options ⇒ no `--options` (DPRC-I4).
        let runner =
            ScriptedRunner::new(vec![("dprc create dprc.1 --label=scratch", ok("dprc.3\n"))]);
        let mc = RestoolMc::with_runner(runner, DprcId::new(1));

        let id = mc
            .dprc_create(
                DprcId::new(1),
                dprc::Options::DEFAULT,
                &ConstructName::from("scratch"),
            )
            .expect("create");

        assert_eq!(id, DprcId::new(3));
        // Exactly one command: no plug/assign, so the child reads back unplugged.
        assert_eq!(mc.runner().calls().len(), 1);
    }

    #[test]
    fn dprc_disconnect_renders_singular_endpoint_flag_at_the_passed_ancestor() {
        let runner =
            ScriptedRunner::new(vec![("dprc disconnect dprc.2 --endpoint=dpni.1", ok(""))]);
        let mc = RestoolMc::with_runner(runner, DprcId::new(1));

        mc.dprc_disconnect(DprcId::new(2), DpniId::new(1))
            .expect("disconnect");

        // The argv names the passed ancestor dprc.2, not the shim's own DEFAULT_CONTAINER.
        assert_eq!(
            mc.runner().calls()[0],
            vec!["dprc", "disconnect", "dprc.2", "--endpoint=dpni.1"],
        );
        // Disconnect alone does not post-sync (V-DPSW-5 rev 5, bead dpaa2-controlplane-dbf.19);
        // the neighbouring `dprc_connect` test proves a mutating verb still syncs.
        assert_eq!(mc.runner().calls().len(), 1);
        assert!(!mc.runner().calls().iter().any(|c| c == &["dprc", "sync"]),);
    }

    #[test]
    fn dpni_get_link_state_reads_the_typed_state_in_one_info_spawn() {
        let runner = ScriptedRunner::new(vec![(
            "dpni info dpni.5",
            ok("endpoint: dpmac.3, link is up\nlink status: 0 - down\n"),
        )]);
        let mc = RestoolMc::with_runner(runner, DprcId::new(1));

        assert_eq!(
            mc.dpni_get_link_state(DpniId::new(5)).expect("link state"),
            LinkState::Down,
        );
        assert_eq!(mc.runner().calls().len(), 1);
    }

    #[test]
    fn dprc_connect_renders_ancestor_form_without_the_root_plug() {
        // DPNI-I9 ancestor form: endpoint1/endpoint2 and NO plug step (pool-objects design D11).
        let runner = ScriptedRunner::new(vec![
            (
                "dprc connect dprc.2 --endpoint1=dpni.5 --endpoint2=dpmac.3",
                ok(""),
            ),
            ("dprc sync", ok("")),
        ]);
        let mc = RestoolMc::with_runner(runner, DprcId::new(1));

        mc.dprc_connect(
            DprcId::new(2),
            DpniId::new(5),
            ObjectRef::new(Family::Dpmac, 3),
        )
        .expect("dprc_connect");

        // Exactly two commands: connect then sync — no assign/plug precedes them.
        assert_eq!(
            mc.runner().calls()[0],
            vec![
                "dprc",
                "connect",
                "dprc.2",
                "--endpoint1=dpni.5",
                "--endpoint2=dpmac.3"
            ],
        );
        assert_eq!(mc.runner().calls().len(), 2);
    }

    #[test]
    fn connect_switch_port_renders_the_sub_indexed_endpoint() {
        // ADR-0022 sub-indexed endpoint: endpoint1 is dpsw.N.ifx, endpoint2 is the peer; then
        // sync, and no plug precedes (the dpsw plugs last, docs/baseline/dpsw.md).
        let runner = ScriptedRunner::new(vec![
            (
                "dprc connect dprc.1 --endpoint1=dpsw.7.0 --endpoint2=dpmac.3",
                ok(""),
            ),
            ("dprc sync", ok("")),
        ]);
        let mc = RestoolMc::with_runner(runner, DprcId::new(1));

        mc.connect_switch_port(
            FakeBackend::DEFAULT_ROOT,
            ObjectRef::new(Family::Dpsw, 7),
            0,
            ObjectRef::new(Family::Dpmac, 3),
        )
        .expect("connect_switch_port");

        assert_eq!(
            mc.runner().calls()[0],
            vec![
                "dprc",
                "connect",
                "dprc.1",
                "--endpoint1=dpsw.7.0",
                "--endpoint2=dpmac.3"
            ],
        );
        assert!(
            !mc.runner()
                .calls()
                .iter()
                .any(|c| c.contains(&"assign".to_owned())),
            "the switch-port connect must not plug"
        );
    }

    #[test]
    fn connect_demux_port_renders_the_sub_indexed_endpoint() {
        // ADR-0022 sub-indexed endpoint: the uplink dpdmux.N.0 faces the dpmac, a downlink
        // dpdmux.N.M faces a dpni; each connect syncs and never plugs (dpdmux-typestate design D3).
        let runner = ScriptedRunner::new(vec![
            (
                "dprc connect dprc.1 --endpoint1=dpdmux.3.0 --endpoint2=dpmac.4",
                ok(""),
            ),
            ("dprc sync", ok("")),
            (
                "dprc connect dprc.1 --endpoint1=dpdmux.3.1 --endpoint2=dpni.7",
                ok(""),
            ),
            ("dprc sync", ok("")),
        ]);
        let mc = RestoolMc::with_runner(runner, DprcId::new(1));
        let dpdmux = ObjectRef::new(Family::Dpdmux, 3);

        mc.connect_demux_port(
            FakeBackend::DEFAULT_ROOT,
            dpdmux,
            0,
            ObjectRef::new(Family::Dpmac, 4),
        )
        .expect("uplink connect");
        mc.connect_demux_port(
            FakeBackend::DEFAULT_ROOT,
            dpdmux,
            1,
            ObjectRef::new(Family::Dpni, 7),
        )
        .expect("downlink connect");

        let calls = mc.runner().calls();
        assert_eq!(
            calls[0],
            vec![
                "dprc",
                "connect",
                "dprc.1",
                "--endpoint1=dpdmux.3.0",
                "--endpoint2=dpmac.4"
            ],
        );
        assert_eq!(
            calls[2],
            vec![
                "dprc",
                "connect",
                "dprc.1",
                "--endpoint1=dpdmux.3.1",
                "--endpoint2=dpni.7"
            ],
        );
        assert!(
            !calls.iter().any(|c| c.contains(&"assign".to_owned())),
            "the demux-port connect must not plug"
        );
    }

    #[test]
    fn dprc_get_connection_reads_peer_and_disconnected() {
        // The `endpoint:` line into a typed peer; `No object associated` ⇒ None (pool-objects design D11).
        let runner = ScriptedRunner::new(vec![
            ("dpni info dpni.5", ok("endpoint: dpmac.3, link is up\n")),
            ("dpni info dpni.6", ok("endpoint: No object associated\n")),
        ]);
        let mc = RestoolMc::with_runner(runner, DprcId::new(1));

        assert_eq!(
            mc.dprc_get_connection(DpniId::new(5)).expect("read"),
            Some(ObjectRef::new(Family::Dpmac, 3)),
        );
        assert_eq!(mc.dprc_get_connection(DpniId::new(6)).expect("read"), None);
    }

    #[test]
    fn dprc_create_renders_nondefault_options() {
        // A non-default mask (topology-changes added) renders an explicit `--options=`.
        let options = dprc::Options {
            topology_changes: true,
            ..dprc::Options::DEFAULT
        };
        let cmd = "dprc create dprc.1 \
            --options=DPRC_CFG_OPT_SPAWN_ALLOWED,DPRC_CFG_OPT_ALLOC_ALLOWED,\
            DPRC_CFG_OPT_OBJ_CREATE_ALLOWED,DPRC_CFG_OPT_TOPOLOGY_CHANGES_ALLOWED \
            --label=scratch"
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        let runner = ScriptedRunner::new(vec![(cmd.as_str(), ok("dprc.4\n"))]);
        let mc = RestoolMc::with_runner(runner, DprcId::new(1));

        let id = mc
            .dprc_create(DprcId::new(1), options, &ConstructName::from("scratch"))
            .expect("create with options");
        assert_eq!(id, DprcId::new(4));
    }

    #[test]
    fn observe_containers_reads_real_options_and_empty_child_is_created() {
        // Each child DPRC row becomes an ObservedContainer; the info here is the
        // DPRC-I4 default mask and an empty child reads the Created face.
        let root = dprc_show(&[
            "dpni.0                          plugged",
            "dprc.2          router          unplugged",
            "dpmac.7                         plugged",
        ]);
        let info = parse::dprc_info(&[
            "DPRC_CFG_OPT_SPAWN_ALLOWED",
            "DPRC_CFG_OPT_ALLOC_ALLOWED",
            "DPRC_CFG_OPT_OBJ_CREATE_ALLOWED",
            "DPRC_CFG_OPT_IRQ_CFG_ALLOWED",
        ]);
        let child = dprc_show(&[]);
        let runner = ScriptedRunner::canned(&[
            ("dprc show dprc.1", &root),
            ("dprc info dprc.2", &info),
            ("dprc show dprc.2", &child),
        ]);
        let mc = RestoolMc::with_runner(runner, DprcId::new(1));

        let seen = mc.observe_containers().expect("observe containers");
        assert_eq!(seen.len(), 1);
        let c = &seen[&DprcId::new(2)];
        assert_eq!(c.label, ConstructName::from("router"));
        assert_eq!(c.placement, Container::Root);
        assert_eq!(c.options, dprc::Options::DEFAULT);
        assert_eq!(c.state.name(), "Created");
        assert!(c.residents.is_empty());
    }

    #[test]
    fn observe_containers_reads_a_nondefault_mask() {
        let root = dprc_show(&["dprc.2          router          unplugged"]);
        let info = parse::dprc_info(&[
            "DPRC_CFG_OPT_SPAWN_ALLOWED",
            "DPRC_CFG_OPT_ALLOC_ALLOWED",
            "DPRC_CFG_OPT_OBJ_CREATE_ALLOWED",
            "DPRC_CFG_OPT_TOPOLOGY_CHANGES_ALLOWED",
        ]);
        let child = dprc_show(&[]);
        let runner = ScriptedRunner::canned(&[
            ("dprc show dprc.1", &root),
            ("dprc info dprc.2", &info),
            ("dprc show dprc.2", &child),
        ]);
        let mc = RestoolMc::with_runner(runner, DprcId::new(1));

        let c = mc.observe_containers().expect("observe")[&DprcId::new(2)].clone();
        assert!(c.options.topology_changes);
        assert_ne!(c.options, dprc::Options::DEFAULT);
    }

    #[test]
    fn observe_containers_populated_child_lists_its_residents() {
        let root = dprc_show(&["dprc.2          router          unplugged"]);
        let info = parse::dprc_info(&[
            "DPRC_CFG_OPT_SPAWN_ALLOWED",
            "DPRC_CFG_OPT_ALLOC_ALLOWED",
            "DPRC_CFG_OPT_OBJ_CREATE_ALLOWED",
            "DPRC_CFG_OPT_IRQ_CFG_ALLOWED",
        ]);
        let child = dprc_show(&[
            "dpni.5          wan0            plugged",
            "dpbp.0                          unplugged",
            "dprc.9          grandchild      unplugged",
        ]);
        let runner = ScriptedRunner::canned(&[
            ("dprc show dprc.1", &root),
            ("dprc info dprc.2", &info),
            ("dprc show dprc.2", &child),
        ]);
        let mc = RestoolMc::with_runner(runner, DprcId::new(1));

        let c = mc.observe_containers().expect("observe")[&DprcId::new(2)].clone();
        assert_eq!(c.state.name(), "Populated");
        // Only dpni.5 and dpbp.0 are residents (grandchild dprc.9 skipped), keyed by ObjectRef (review M1; PASS3-F14).
        assert_eq!(c.residents.len(), 2);
        assert!(!c.residents.contains_key(&ObjectRef::new(Family::Dprc, 9)));
        let dpni = &c.residents[&ObjectRef::new(Family::Dpni, 5)];
        assert_eq!(dpni.origin, None);
        assert!(dpni.plugged);
        assert!(!c.residents[&ObjectRef::new(Family::Dpbp, 0)].plugged);
    }

    #[test]
    fn observe_containers_same_ordinal_plugged_and_unplugged_both_plan_unplug() {
        // PASS3-F14 producer half (review M1/M2): same-ordinal residents of two families both count; the plugged one plans its unplug.
        let root = dprc_show(&["dprc.2          router          unplugged"]);
        let info = parse::dprc_info(&[
            "DPRC_CFG_OPT_SPAWN_ALLOWED",
            "DPRC_CFG_OPT_ALLOC_ALLOWED",
            "DPRC_CFG_OPT_OBJ_CREATE_ALLOWED",
        ]);
        let child = dprc_show(&[
            "dpbp.0                          plugged",
            "dpmcp.0                         unplugged",
        ]);
        let runner = ScriptedRunner::canned(&[
            ("dprc show dprc.1", &root),
            ("dprc info dprc.2", &info),
            ("dprc show dprc.2", &child),
        ]);
        let mc = RestoolMc::with_runner(runner, DprcId::new(1));

        let c = mc.observe_containers().expect("observe")[&DprcId::new(2)].clone();
        assert_eq!(c.residents.len(), 2, "dpbp.0 and dpmcp.0 both count");
        let dpbp0 = ObjectRef::new(Family::Dpbp, 0);
        assert_eq!(c.residents[&dpbp0].origin, None);
        let plan = dprc_plan::plan_teardown(&c);
        assert!(
            plan.steps
                .contains(&dprc_plan::ContainerStep::UnplugResident { object: dpbp0 }),
            "the plugged dpbp.0 is unplugged by its ObjectRef before destroy",
        );
    }

    #[test]
    fn observe_containers_errors_on_a_refused_info_read() {
        let root = dprc_show(&["dprc.2          router          unplugged"]);
        let runner = ScriptedRunner::canned(&[
            ("dprc show dprc.1", &root),
            ("dprc info dprc.2", "container id: 2\nicid: 27\n"),
        ]);
        let mc = RestoolMc::with_runner(runner, DprcId::new(1));
        match mc.observe_containers().expect_err("refused info") {
            Error::Parse(msg) => assert!(msg.contains("dprc.2"), "{msg}"),
            other => panic!("expected Parse, got {other:?}"),
        }
    }

    #[test]
    fn observe_container_scopes_spawns_to_one_child() {
        // Scoped read: root show recovers the label, then only this child's own info/show fire — the sibling `dprc.3` is never touched (dpni-typestate task 4.2).
        let root = dprc_show(&[
            "dprc.2          router          unplugged",
            "dprc.3          other           unplugged",
        ]);
        let info = parse::dprc_info(&[
            "DPRC_CFG_OPT_SPAWN_ALLOWED",
            "DPRC_CFG_OPT_ALLOC_ALLOWED",
            "DPRC_CFG_OPT_OBJ_CREATE_ALLOWED",
        ]);
        let child = dprc_show(&[]);
        let runner = ScriptedRunner::canned(&[
            ("dprc show dprc.1", &root),
            ("dprc info dprc.2", &info),
            ("dprc show dprc.2", &child),
        ]);
        let mc = RestoolMc::with_runner(runner, DprcId::new(1));

        let c = mc
            .observe_container(DprcId::new(2))
            .expect("observe one")
            .expect("dprc.2 is a child of the root");
        assert_eq!(c.label, ConstructName::from("router"));
        assert_eq!(c.options, dprc::Options::DEFAULT);
        // Exactly the root show plus dprc.2's own info/show — never the sibling dprc.3.
        let calls = mc.runner().calls();
        assert_eq!(calls.len(), 3);
        assert!(calls.iter().all(|c| !c.contains(&"dprc.3".to_owned())));
    }

    #[test]
    fn observe_container_absent_child_is_none() {
        // Honest absence (dpni-typestate task 4.2): an id with no child row is `Ok(None)`, no per-child spawn.
        let root = dprc_show(&["dprc.2          router          unplugged"]);
        let runner = ScriptedRunner::canned(&[("dprc show dprc.1", &root)]);
        let mc = RestoolMc::with_runner(runner, DprcId::new(1));

        assert!(
            mc.observe_container(DprcId::new(9))
                .expect("absence is not an error")
                .is_none()
        );
        assert_eq!(mc.runner().calls().len(), 1);
    }

    #[test]
    fn observe_container_errors_on_a_refused_info_read() {
        // A genuine query failure stays `Err`: the child is present but its info has no options line (dpni-typestate task 4.2).
        let root = dprc_show(&["dprc.2          router          unplugged"]);
        let runner = ScriptedRunner::canned(&[
            ("dprc show dprc.1", &root),
            ("dprc info dprc.2", "container id: 2\nicid: 27\n"),
        ]);
        let mc = RestoolMc::with_runner(runner, DprcId::new(1));
        match mc
            .observe_container(DprcId::new(2))
            .expect_err("refused info")
        {
            Error::Parse(msg) => assert!(msg.contains("dprc.2"), "{msg}"),
            other => panic!("expected Parse, got {other:?}"),
        }
    }

    #[test]
    fn dprc_destroy_issues_destroy() {
        let runner = ScriptedRunner::new(vec![("dprc destroy dprc.2", ok(""))]);
        let mc = RestoolMc::with_runner(runner, DprcId::new(1));
        mc.dprc_destroy(DprcId::new(2)).expect("destroy");
        assert_eq!(mc.runner().calls()[0], vec!["dprc", "destroy", "dprc.2"]);
    }

    #[test]
    fn dprc_assign_places_child_and_sets_plugged() {
        let runner = ScriptedRunner::new(vec![(
            "dprc assign dprc.1 --object=dpbp.0 --child=dprc.2 --plugged=1",
            ok(""),
        )]);
        let mc = RestoolMc::with_runner(runner, DprcId::new(1));
        mc.dprc_assign(
            DprcId::new(1),
            ObjectRef::new(Family::Dpbp, 0),
            Some(DprcId::new(2)),
            Some(true),
        )
        .expect("assign");
        assert_eq!(
            mc.runner().calls()[0],
            vec![
                "dprc",
                "assign",
                "dprc.1",
                "--object=dpbp.0",
                "--child=dprc.2",
                "--plugged=1"
            ]
        );
    }

    #[test]
    fn dprc_unassign_moves_object_up_to_parent() {
        let runner = ScriptedRunner::new(vec![(
            "dprc unassign dprc.1 --child=dprc.2 --object=dpbp.0",
            ok(""),
        )]);
        let mc = RestoolMc::with_runner(runner, DprcId::new(1));
        mc.dprc_unassign(
            DprcId::new(1),
            DprcId::new(2),
            ObjectRef::new(Family::Dpbp, 0),
        )
        .expect("unassign");
        assert_eq!(
            mc.runner().calls()[0],
            vec![
                "dprc",
                "unassign",
                "dprc.1",
                "--child=dprc.2",
                "--object=dpbp.0"
            ]
        );
    }

    #[test]
    fn dprc_set_label_rewrites_the_container_label() {
        let runner = ScriptedRunner::new(vec![("dprc set-label dprc.2 --label=scratch", ok(""))]);
        let mc = RestoolMc::with_runner(runner, DprcId::new(1));
        mc.dprc_set_label(DprcId::new(2), &ConstructName::from("scratch"))
            .expect("set-label");
        assert_eq!(
            mc.runner().calls()[0],
            vec!["dprc", "set-label", "dprc.2", "--label=scratch"]
        );
    }

    #[test]
    fn dprc_set_locked_locks_the_hierarchy() {
        let runner = ScriptedRunner::new(vec![("dprc set-locked dprc.2 --locked=1", ok(""))]);
        let mc = RestoolMc::with_runner(runner, DprcId::new(1));
        mc.dprc_set_locked(DprcId::new(2), true)
            .expect("set-locked");
        assert_eq!(
            mc.runner().calls()[0],
            vec!["dprc", "set-locked", "dprc.2", "--locked=1"]
        );
    }

    #[test]
    fn mc_status_refusal_carries_the_raw_status() {
        // A no-privilege sibling move (0x4): the shim reports the raw status for the
        // core to judge (design D4; ADR-0003), never a scraped string.
        let runner = ScriptedRunner::new(vec![(
            "dprc assign dprc.1 --object=dpbp.0 --child=dprc.2",
            refused("MC error: No privilege (status 0x4)"),
        )]);
        let mc = RestoolMc::with_runner(runner, DprcId::new(1));
        let err = mc
            .dprc_assign(
                DprcId::new(1),
                ObjectRef::new(Family::Dpbp, 0),
                Some(DprcId::new(2)),
                None,
            )
            .expect_err("refused");
        assert!(matches!(err, Error::McStatus { status: 4 }), "got {err:?}");
    }

    #[test]
    fn client_guard_refusal_is_a_distinct_typed_error() {
        // The plugged-move guard (DPRC-I3) fires before any MC command, so there is no
        // status token; it must surface as `RestoolGuard`, distinguishable from an MC
        // status refusal (the create-scenario's companion contract).
        let guard =
            "error: cannot be moved because it is currently in plugged state; unplug it first";
        let runner = ScriptedRunner::new(vec![(
            "dprc assign dprc.1 --object=dpbp.0 --child=dprc.2",
            refused(guard),
        )]);
        let mc = RestoolMc::with_runner(runner, DprcId::new(1));
        let err = mc
            .dprc_assign(
                DprcId::new(1),
                ObjectRef::new(Family::Dpbp, 0),
                Some(DprcId::new(2)),
                None,
            )
            .expect_err("refused");
        match err {
            Error::RestoolGuard { detail } => assert!(detail.contains("plugged state")),
            other => panic!("expected RestoolGuard, got {other:?}"),
        }
    }

    #[test]
    fn destroy_distinguishes_mc_ebusy_from_client_guard() {
        // Destroying a container with a plugged resident is refused. Two shapes must
        // stay distinct: the MC's own `-EBUSY` (a status token ⇒ `McStatus`) and a
        // restool client-side pre-check (no token ⇒ `RestoolGuard`).
        let mc_ebusy = RestoolMc::with_runner(
            ScriptedRunner::new(vec![(
                "dprc destroy dprc.2",
                refused("MC error: Device is busy (status 0xa)"),
            )]),
            DprcId::new(1),
        );
        assert!(matches!(
            mc_ebusy.dprc_destroy(DprcId::new(2)).expect_err("ebusy"),
            Error::McStatus { status: 0xa }
        ));

        let client_guard = RestoolMc::with_runner(
            ScriptedRunner::new(vec![(
                "dprc destroy dprc.2",
                refused("error: container still holds plugged objects; unplug them first"),
            )]),
            DprcId::new(1),
        );
        assert!(matches!(
            client_guard
                .dprc_destroy(DprcId::new(2))
                .expect_err("guard"),
            Error::RestoolGuard { .. }
        ));
    }

    #[test]
    fn signal_death_is_a_backend_error_not_a_client_guard() {
        // A restool killed by a signal has no exit code; that is transport failure, not a
        // client-side refusal, so it must not collapse to RestoolGuard (review M10; PASS3-F8).
        let killed = RunOutcome {
            stdout: String::new(),
            stderr: String::new(),
            code: None,
        };
        let mc = RestoolMc::with_runner(
            ScriptedRunner::new(vec![("dprc destroy dprc.2", killed)]),
            DprcId::new(1),
        );
        assert!(matches!(
            mc.dprc_destroy(DprcId::new(2)).expect_err("signal death"),
            Error::Backend(_)
        ));
    }

    #[test]
    fn the_portal_open_einval_is_retried_until_it_clears() {
        // A concurrent restool held /dev/dprc.1 for one open, then released it: the shim
        // re-runs the identical verb and the second open succeeds (V-CONC-1; bead f59).
        let runner = SequencedRunner::new(vec![portal_einval(), ok("")]);
        let mc = RestoolMc::with_runner(runner, DprcId::new(1));
        mc.dprc_destroy(DprcId::new(2)).expect("retry recovers");
        assert_eq!(mc.runner().calls().len(), 2, "one retry, one success");
    }

    #[test]
    fn the_portal_open_einval_gives_up_busy_not_refused() {
        // The opener never releases: the shim exhausts its bounded attempts and surfaces
        // the distinct portal-busy error — honest, never a fabricated MC verdict (bead f59).
        let runner =
            SequencedRunner::new((0..PORTAL_OPEN_ATTEMPTS).map(|_| portal_einval()).collect());
        let mc = RestoolMc::with_runner(runner, DprcId::new(1));
        let err = mc.dprc_destroy(DprcId::new(2)).expect_err("busy");
        assert!(
            matches!(err, Error::PortalBusy { attempts, .. } if attempts == PORTAL_OPEN_ATTEMPTS),
            "got {err:?}"
        );
        let rendered = err.to_string();
        assert!(rendered.contains("busy"), "names busy: {rendered}");
        assert!(rendered.contains("attempts"), "names attempts: {rendered}");
        assert!(!rendered.contains("refused"), "never refused: {rendered}");
        assert_eq!(
            mc.runner().calls().len(),
            PORTAL_OPEN_ATTEMPTS as usize,
            "bounded give-up"
        );
    }

    #[test]
    fn the_plugged_move_guard_is_not_retried() {
        // DPRC-I3's plugged-move pre-check is a decided client-side refusal, not the
        // single-opener collision: it stays RestoolGuard, invoked exactly once (bead f59).
        let guard =
            "error: cannot be moved because it is currently in plugged state; unplug it first";
        let runner = ScriptedRunner::new(vec![("dprc destroy dprc.2", refused(guard))]);
        let mc = RestoolMc::with_runner(runner, DprcId::new(1));
        let err = mc.dprc_destroy(DprcId::new(2)).expect_err("guard");
        match err {
            Error::RestoolGuard { detail } => assert!(detail.contains("plugged state")),
            other => panic!("expected RestoolGuard, got {other:?}"),
        }
        assert_eq!(mc.runner().calls().len(), 1, "guard is not retried");
    }

    #[test]
    fn the_mc_create_status_is_not_retried() {
        // A 0x8 status means a create DID reach the MC: retrying risks a double-create, so
        // McStatus is never retried — one invocation, raw byte surfaced (bead f59).
        let runner = ScriptedRunner::new(vec![(
            "dprc destroy dprc.2",
            refused("MC error: No resources (status 0x8)"),
        )]);
        let mc = RestoolMc::with_runner(runner, DprcId::new(1));
        let err = mc.dprc_destroy(DprcId::new(2)).expect_err("status");
        assert!(
            matches!(err, Error::McStatus { status: 0x8 }),
            "got {err:?}"
        );
        assert_eq!(
            mc.runner().calls().len(),
            1,
            "an MC status is never retried"
        );
    }

    // dpmac info bodies shaped after models/board/baselines/reference.json. `ep` is
    // the raw `endpoint:` value (e.g. "dpni.0, link is up" or "No object associated").
    fn dpmac_info_ep(rate: i64, eth: &str, ep: &str) -> String {
        format!(
            "DPMAC ethernet interface: {eth}\nDPMAC link type: DPMAC_LINK_TYPE_PHY\n\
             MAC address: 00:11:22:33:44:55\nendpoint: {ep}\n\
             maximum supported rate {rate} Mbps\n"
        )
    }

    // An unconnected dpmac (the common case for the ceiling/availability assertions).
    fn dpmac_info(rate: i64, eth: &str) -> String {
        dpmac_info_ep(rate, eth, "No object associated")
    }

    // A realistic `dprc show` body: header, contains-line, then `family.N [label]
    // plugged-state` rows (ADR-0010 Consequences: the label column is surfaced).
    fn dprc_show(rows: &[&str]) -> String {
        let mut s = format!("dprc.1 contains {} objects:\n", rows.len());
        s.push_str("object          label           plugged-state\n");
        for r in rows {
            s.push_str(r);
            s.push('\n');
        }
        s
    }

    const RESOURCES: &str = "bp: 63\nmcp: 203\nswp: 49\nswpch.2wq: 48\nfq: 1981\n";

    #[test]
    fn read_inventory_assembles_offers_availability_and_ceilings() {
        // Unlabelled residents (the DPL's own): every dpmac here is unconnected, and
        // dpni.0 carries no label — reported verbatim as an empty label, which the api
        // side reads as the DPL resident.
        let show = dprc_show(&[
            "dpni.0                          plugged",
            "dpmac.3                         unplugged",
            "dpmac.4                         plugged",
            "dpmac.17                        plugged",
        ]);
        let info3 = dpmac_info(25_000, "DPMAC_ETH_IF_CAUI");
        let info4 = dpmac_info(25_000, "DPMAC_ETH_IF_CAUI");
        let info17 = dpmac_info(1000, "DPMAC_ETH_IF_RGMII");
        let runner = ScriptedRunner::canned(&[
            ("dprc show dprc.1", &show),
            ("dpmac info dpmac.3", &info3),
            ("dpmac info dpmac.4", &info4),
            ("dpmac info dpmac.17", &info17),
            ("dprc show mc.global --resources", RESOURCES),
        ]);
        let mc = RestoolMc::with_runner(runner, DprcId::new(1)).with_cores(16);

        let inv = mc.read_inventory().expect("inventory");

        assert_eq!(inv.cpus, 16);
        // The library transcribes only the management-plane row: dpmac.17 Reserved,
        // dpmac.3 and dpmac.4 free (ADR-0003 §4 binds the harness envelope, not the library).
        assert_eq!(inv.dpmacs[&DpmacId::new(3)].avail, Availability::Free);
        assert!(matches!(
            inv.dpmacs[&DpmacId::new(17)].avail,
            Availability::Reserved(_)
        ));
        assert_eq!(inv.dpmacs[&DpmacId::new(4)].avail, Availability::Free);
        assert_eq!(inv.dpmacs[&DpmacId::new(4)].max_rate, 25_000);

        // ADR-0011 per-family ceilings: dpbp/dpcon counted (V-DPCON-2), dpmcp/dpni
        // observed, rest unknown.
        assert_eq!(inv.ceilings[&Family::Dpbp], Ceiling::Counted(63));
        assert!(matches!(
            inv.ceilings[&Family::Dpmcp],
            Ceiling::Observed { n: 203, .. }
        ));
        assert!(matches!(
            inv.ceilings[&Family::Dpni],
            Ceiling::Observed { n: 18, .. }
        ));
        assert_eq!(inv.ceilings[&Family::Dpio], Ceiling::Unknown);
        assert_eq!(inv.ceilings[&Family::Dpcon], Ceiling::Counted(48));
        // An empty listing mints nothing (an absent row in a listed one reads zero, below).
        assert_eq!(
            ceiling_of(Family::Dpcon, &BTreeMap::new()),
            Ceiling::Unknown
        );

        // ADR-0010 §4: the unlabelled dpni.0 reports an empty label verbatim.
        assert_eq!(inv.labels.get(&(Family::Dpni, 0)), Some(&String::new()));
    }

    #[test]
    fn a_drained_row_absent_from_a_listed_pool_set_reads_zero() {
        // ADR-0011 decision 1: the V-ROLLBACK-1 rev-9 pool-post capture lists no `bp:` row.
        let drained = parse::parse_resources(include_str!(
            "../tests/fixtures/mc_global_resources_drained.txt"
        ));
        assert_eq!(ceiling_of(Family::Dpbp, &drained), Ceiling::Counted(0));
        assert_eq!(ceiling_of(Family::Dpcon, &drained), Ceiling::Counted(64));
        // The dpcon arm decodes the same way.
        let drained = parse::parse_resources("bp: 3\nmcp: 182\nswp: 49\n");
        assert_eq!(ceiling_of(Family::Dpcon, &drained), Ceiling::Counted(0));
        assert_eq!(ceiling_of(Family::Dpbp, &drained), Ceiling::Counted(3));
    }

    #[test]
    fn foreign_dpni_makes_the_dpmac_it_anchors_foreign() {
        // The withheld assertion (gqf.41): an unlabelled dpni.0 anchored by a
        // non-reserved dpmac.7 makes that port Foreign — the backend reports the raw
        // empty owner verbatim, and the api side (availability_of) judges empty ⇒ the
        // DPL resident "dpl".
        let show = dprc_show(&[
            "dpni.0                          plugged",
            "dpmac.7                         plugged",
        ]);
        let info7 = dpmac_info_ep(10_000, "DPMAC_ETH_IF_XFI", "dpni.0, link is up");
        let runner = ScriptedRunner::canned(&[
            ("dprc show dprc.1", &show),
            ("dpmac info dpmac.7", &info7),
            ("dprc show mc.global --resources", RESOURCES),
        ]);
        let inv = RestoolMc::with_runner(runner, DprcId::new(1))
            .read_inventory()
            .expect("inventory");

        assert_eq!(inv.labels.get(&(Family::Dpni, 0)), Some(&String::new()));
        assert_eq!(
            inv.dpmacs[&DpmacId::new(7)].avail,
            Availability::Foreign(String::new())
        );
    }

    #[test]
    fn a_labelled_dpni_reports_its_label_as_the_dpmac_owner() {
        // The backend never judges (ADR-0010 §4 refined by ADR-0015): a dpni wearing a
        // construct name is reported with that raw label, and the dpmac it anchors is
        // Foreign(that name). Whether the name is ours is the api side's call —
        // Inventory::availability_of demotes it to Free when the name is declared.
        let show = dprc_show(&[
            "dpni.0          wan0            plugged",
            "dpmac.7                         plugged",
        ]);
        let info7 = dpmac_info_ep(10_000, "DPMAC_ETH_IF_XFI", "dpni.0, link is up");
        let runner = ScriptedRunner::canned(&[
            ("dprc show dprc.1", &show),
            ("dpmac info dpmac.7", &info7),
            ("dprc show mc.global --resources", RESOURCES),
        ]);
        let inv = RestoolMc::with_runner(runner, DprcId::new(1))
            .read_inventory()
            .expect("inventory");

        assert_eq!(inv.labels.get(&(Family::Dpni, 0)), Some(&"wan0".to_owned()));
        assert_eq!(
            inv.dpmacs[&DpmacId::new(7)].avail,
            Availability::Foreign("wan0".to_owned())
        );
    }

    #[test]
    fn reserved_matrix_wins_over_foreign() {
        // Precedence: dpmac.17 anchors an unlabelled (foreign) dpni.0 yet stays
        // Reserved — the ADR-0003 §3 safety matrix is the strongest rule.
        let show = dprc_show(&[
            "dpni.0                          plugged",
            "dpmac.17                        plugged",
        ]);
        let info17 = dpmac_info_ep(1000, "DPMAC_ETH_IF_RGMII", "dpni.0, link is up");
        let runner = ScriptedRunner::canned(&[
            ("dprc show dprc.1", &show),
            ("dpmac info dpmac.17", &info17),
            ("dprc show mc.global --resources", RESOURCES),
        ]);
        let inv = RestoolMc::with_runner(runner, DprcId::new(1))
            .read_inventory()
            .expect("inventory");

        assert!(matches!(
            inv.dpmacs[&DpmacId::new(17)].avail,
            Availability::Reserved(_)
        ));
    }

    #[test]
    fn third_party_label_is_the_owner() {
        // A non-empty label that is not ours names its owner directly.
        let show = dprc_show(&[
            "dpni.5          vendor          plugged",
            "dpmac.7                         plugged",
        ]);
        let info7 = dpmac_info_ep(10_000, "DPMAC_ETH_IF_XFI", "dpni.5, link is up");
        let runner = ScriptedRunner::canned(&[
            ("dprc show dprc.1", &show),
            ("dpmac info dpmac.7", &info7),
            ("dprc show mc.global --resources", RESOURCES),
        ]);
        let inv = RestoolMc::with_runner(runner, DprcId::new(1))
            .read_inventory()
            .expect("inventory");

        assert_eq!(
            inv.labels.get(&(Family::Dpni, 5)),
            Some(&"vendor".to_owned())
        );
        assert_eq!(
            inv.dpmacs[&DpmacId::new(7)].avail,
            Availability::Foreign("vendor".to_owned())
        );
    }

    /// The `mac address:` line, built from the domain type so no MAC literal appears in
    /// source text (public-repo leak-scan); `MacAddr` Display renders the canonical form.
    fn mac_line() -> String {
        format!("mac address: {}\n", MacAddr::new([2, 0, 0, 0, 0, 7]))
    }

    /// A faithful `dpni info` body with the full `dpni_attr` block, transcribed from
    /// `restool/dpni_commands.c` `print_dpni_attr` (the dot-spelled options line, the
    /// split `num_rx_tcs`/`num_tx_tcs`, the read-back `mac_entries`/`vlan_entries`
    /// spellings, and the added `qos_key_size`/`fs_key_size` — no `dist_key_size`).
    fn dpni_info_full_attr() -> String {
        format!(
            "dpni version: 8.5\n\
             dpni id: 7\n\
             plugged state: plugged\n\
             endpoint: dpmac.7, link is up\n\
             {}\
             max frame length: 1536\n\
             dpni_attr.options value is: 0x800003d0\n\
             num_queues: 16\n\
             num_cgs: 24\n\
             num_rx_tcs: 8\n\
             num_tx_tcs: 16\n\
             mac_entries: 16\n\
             vlan_entries: 16\n\
             qos_entries: 64\n\
             fs_entries: 1\n\
             qos_key_size: 24\n\
             fs_key_size: 24\n\
             num_channels: 1\n\
             num_opr: 0\n\
             ingress_all_frames: 3150\n\
             egress_all_frames: 42\n",
            mac_line()
        )
    }

    #[test]
    fn options_mask_is_the_computed_pmd_value() {
        // PMD's five flags + PfdrInPeb: 0x100|0x200|0x10|0x40|0x80|0x80000000 = 0x800003d0.
        assert_eq!(dpni_options_mask(&Profile::Pmd.mask()), 0x8000_03d0);
        assert_eq!(dpni_options_mask(&Profile::Kernel.mask()), 0x0010);
        assert_eq!(dpni_options_mask(&OptionMask::empty()), 0);
    }

    #[test]
    fn options_decode_round_trips_and_rejects_unnamed_bits() {
        assert_eq!(decode_dpni_options(0x8000_03d0), Some(Profile::Pmd.mask()));
        // A bit with no vocabulary variant (NO_FS 0x20) is an honest gap, not a guess.
        assert_eq!(decode_dpni_options(0x0020), None);
        assert_eq!(decode_dpni_options(0), Some(OptionMask::empty()));
    }

    #[test]
    fn create_args_render_from_the_typed_block() {
        // Every nonzero sizing flag rides, omitted ones (0 ⇒ MC default) do not, and
        // options is one raw mask — never a name token.
        let args = dpni_create_args(&Profile::Pmd.cfg(), 16);
        assert_eq!(&args[..3], &["--script", "dpni", "create"]);
        assert!(args.contains(&"--options=0x800003d0".to_owned()));
        for present in [
            "--num-queues=16",
            "--num-tcs=16",
            "--vlan-filter-entries=16",
            "--qos-entries=64",
            "--fs-entries=1",
            "--num-cgs=24",
            "--num-channels=1",
        ] {
            assert!(args.iter().any(|a| a == present), "expected {present}");
        }
        for omitted in ["--mac-filter-entries", "--dist-key-size", "--num-opr"] {
            assert!(!args.iter().any(|a| a.starts_with(omitted)), "{omitted}");
        }

        // The bare block is only --num-queues (host fallback).
        assert_eq!(
            dpni_create_args(&DpniCfg::defaults(), 1),
            vec!["--script", "dpni", "create", "--num-queues=1"]
        );
    }

    #[test]
    fn observation_maps_the_readback_asymmetries() {
        // The asymmetric read-back resolves: num_tx_tcs ⇒ num_tcs, num_channels ⇒
        // num_ceetm_ch; DpniObservation has no dist_key_size field (dpni-typestate design D4).
        let attr = parse::parse_dpni_info(&dpni_info_full_attr())
            .attr
            .expect("attr block present");
        let obs = map_dpni_observation(&attr).expect("maps cleanly");

        assert_eq!(obs.options, Profile::Pmd.mask());
        assert_eq!(obs.num_queues.get(), 16);
        assert_eq!(
            obs.num_tcs.get(),
            16,
            "from num_tx_tcs, the cfg-settable half"
        );
        assert_eq!(obs.mac_filter_entries.get(), 16, "from mac_entries");
        assert_eq!(obs.vlan_filter_entries.get(), 16, "from vlan_entries");
        assert_eq!(obs.qos_entries.get(), 64);
        assert_eq!(obs.fs_entries.get(), 1);
        assert_eq!(obs.num_cgs.get(), 24);
        assert_eq!(obs.num_ceetm_ch.get(), 1, "from num_channels");
        assert_eq!(obs.num_opr.get(), 0);

        // Split/informational read-back stays on the raw struct (num_rx_tcs distinct from tx).
        assert_eq!(attr.num_rx_tcs, Some(8));
        assert_eq!(attr.num_tx_tcs, Some(16));
        assert_eq!(attr.qos_key_size, Some(24));
        assert_eq!(attr.fs_key_size, Some(24));
        assert_eq!(attr.num_channels, Some(1));
    }

    #[test]
    fn observe_fills_cfg_observation_from_the_attr_block() {
        let root = dprc_show(&["dpni.7          wan0            plugged"]);
        let runner = ScriptedRunner::canned(&[
            ("dprc show dprc.1", &root),
            ("dpni info dpni.7", &dpni_info_full_attr()),
        ]);
        let mc = RestoolMc::with_runner(runner, DprcId::new(1));
        let topo = mc.observe().expect("observe");
        let dpni = &topo.dpnis[0];
        let obs = dpni.cfg_observation.as_ref().expect("cfg observation");
        assert_eq!(obs.num_tcs.get(), 16);
        assert_eq!(obs.num_ceetm_ch.get(), 1);
        assert_eq!(obs.options, Profile::Pmd.mask());
    }

    #[test]
    fn observe_leaves_cfg_observation_none_without_an_attr_block() {
        // No attr block ⇒ cfg_observation None; endpoint/mac parsing unchanged.
        let root = dprc_show(&["dpni.7          wan0            plugged"]);
        let info = format!(
            "dpni version: 8.5\nendpoint: dpmac.7, link is up\n{}",
            mac_line()
        );
        let runner =
            ScriptedRunner::canned(&[("dprc show dprc.1", &root), ("dpni info dpni.7", &info)]);
        let mc = RestoolMc::with_runner(runner, DprcId::new(1));
        let topo = mc.observe().expect("observe");
        let dpni = &topo.dpnis[0];
        assert!(dpni.cfg_observation.is_none(), "no attr block ⇒ None");
        assert_eq!(dpni.connected_to, Some(DpmacId::new(7)));
        assert_eq!(dpni.mac, Some(MacAddr::new([2, 0, 0, 0, 0, 7])));
    }

    #[test]
    fn set_mac_round_trips_via_readback() {
        // Re-observation (parsed mac), not the exit status, is the convergence oracle
        // (`docs/baseline/dpni.md` "Silent-failure notes": exit 0 is not convergence).
        let root = dprc_show(&["dpni.7          wan0            plugged"]);
        let mac = MacAddr::new([2, 0, 0, 0, 0, 7]);
        let info = format!(
            "dpni version: 8.5\nendpoint: dpmac.7, link is up\n{}",
            mac_line()
        );
        let update = format!("dpni update dpni.7 --mac-addr={mac}");
        let runner = ScriptedRunner::new(vec![
            (update.as_str(), ok("")),
            ("dprc sync", ok("")),
            ("dprc show dprc.1", ok(&root)),
            ("dpni info dpni.7", ok(&info)),
        ]);
        let mc = RestoolMc::with_runner(runner, DprcId::new(1));
        mc.set_mac(DpniId::new(7), mac).expect("set mac");
        let topo = mc.observe().expect("observe");
        assert_eq!(
            topo.dpnis[0].mac,
            Some(mac),
            "read-back reports the new MAC"
        );
    }

    // ---- pool-family create/destroy/observe verbs (pool-objects task 3.1) ----

    #[test]
    fn dpbp_create_renders_bare_container_stamps_and_plugs() {
        // dpbp create is `--container` only (zero options); create → plug → stamp is the
        // create_and_plug sequence, and the created ref comes back typed.
        let runner = ScriptedRunner::new(vec![
            ("--script dpbp create --container=dprc.1", ok("dpbp.0\n")),
            ("dprc assign dprc.1 --object=dpbp.0 --plugged=1", ok("")),
            ("dprc set-label dpbp.0 --label=vpp", ok("")),
        ]);
        let mc = RestoolMc::with_runner(runner, DprcId::new(1));
        let obj = mc
            .dpbp_create(None, &ConstructName::from("vpp"))
            .expect("create dpbp");
        assert_eq!(obj, ObjectRef::new(Family::Dpbp, 0));
        let calls = mc.runner().calls();
        assert_eq!(
            calls[0],
            vec!["--script", "dpbp", "create", "--container=dprc.1"]
        );
        assert_eq!(
            calls[1],
            vec!["dprc", "assign", "dprc.1", "--object=dpbp.0", "--plugged=1"]
        );
        assert_eq!(calls[2], vec!["dprc", "set-label", "dpbp.0", "--label=vpp"]);
    }

    #[test]
    fn pool_create_in_a_child_plugs_in_that_child_not_the_root() {
        // pool-objects task 3.3: a create carrying an explicit child targets both the create
        // AND the plug at that child — allocation never crosses a container (DPRC-I3).
        let runner = ScriptedRunner::new(vec![
            ("--script dpbp create --container=dprc.5", ok("dpbp.0\n")),
            ("dprc assign dprc.5 --object=dpbp.0 --plugged=1", ok("")),
            ("dprc set-label dpbp.0 --label=vpp", ok("")),
        ]);
        let mc = RestoolMc::with_runner(runner, DprcId::new(1));
        let obj = mc
            .dpbp_create(Some(DprcId::new(5)), &ConstructName::from("vpp"))
            .expect("create dpbp in child");
        assert_eq!(obj, ObjectRef::new(Family::Dpbp, 0));
        let calls = mc.runner().calls();
        assert_eq!(
            calls[0],
            vec!["--script", "dpbp", "create", "--container=dprc.5"]
        );
        assert_eq!(
            calls[1],
            vec!["dprc", "assign", "dprc.5", "--object=dpbp.0", "--plugged=1"],
            "the plug targets the child, not dprc.1"
        );
        assert_eq!(calls[2], vec!["dprc", "set-label", "dpbp.0", "--label=vpp"]);
    }

    #[test]
    fn create_dpni_in_renders_cfg_container_stamp_then_child_plug() {
        // pool-objects task 3.3: a bare child dpni — the rendered cfg block + `--container`,
        // stamp before plug (ABA guard), plug in the child; no dependency chain, no connect.
        let cfg = DpniCfg {
            num_queues: NumQueues::new(4).expect("4 is in range"),
            ..DpniCfg::defaults()
        };
        let runner = ScriptedRunner::new(vec![
            (
                "--script dpni create --num-queues=4 --container=dprc.5",
                ok("dpni.9\n"),
            ),
            ("dprc set-label dpni.9 --label=vpp", ok("")),
            ("dprc assign dprc.5 --object=dpni.9 --plugged=1", ok("")),
        ]);
        let mc = RestoolMc::with_runner(runner, DprcId::new(1));
        let id = mc
            .create_dpni_in(DprcId::new(5), &cfg, &ConstructName::from("vpp"))
            .expect("bare child dpni");
        assert_eq!(id, DpniId::new(9));
        let calls = mc.runner().calls();
        // Exactly three verbs: create, stamp, plug — no dpbp/dpmcp/dpcon chain, no connect.
        assert_eq!(calls.len(), 3, "no dependency chain and no connect");
        assert_eq!(
            calls[0],
            vec![
                "--script",
                "dpni",
                "create",
                "--num-queues=4",
                "--container=dprc.5"
            ]
        );
        assert_eq!(calls[1], vec!["dprc", "set-label", "dpni.9", "--label=vpp"]);
        assert_eq!(
            calls[2],
            vec!["dprc", "assign", "dprc.5", "--object=dpni.9", "--plugged=1"]
        );
    }

    #[test]
    fn dpmcp_create_renders_bare_container() {
        let runner = ScriptedRunner::new(vec![
            ("--script dpmcp create --container=dprc.1", ok("dpmcp.0\n")),
            ("dprc assign dprc.1 --object=dpmcp.0 --plugged=1", ok("")),
            ("dprc set-label dpmcp.0 --label=vpp", ok("")),
        ]);
        let mc = RestoolMc::with_runner(runner, DprcId::new(1));
        let obj = mc
            .dpmcp_create(None, &ConstructName::from("vpp"))
            .expect("create dpmcp");
        assert_eq!(obj, ObjectRef::new(Family::Dpmcp, 0));
        assert_eq!(
            mc.runner().calls()[0],
            vec!["--script", "dpmcp", "create", "--container=dprc.1"]
        );
    }

    #[test]
    fn dpcon_create_renders_num_priorities() {
        // dpcon's sole option is `--num-priorities` (default 2), ahead of `--container`.
        let runner = ScriptedRunner::new(vec![
            (
                "--script dpcon create --num-priorities=2 --container=dprc.1",
                ok("dpcon.0\n"),
            ),
            ("dprc assign dprc.1 --object=dpcon.0 --plugged=1", ok("")),
            ("dprc set-label dpcon.0 --label=vpp", ok("")),
        ]);
        let mc = RestoolMc::with_runner(runner, DprcId::new(1));
        let obj = mc
            .dpcon_create(
                None,
                Priorities::new(2).expect("2 is in 1..=8"),
                &ConstructName::from("vpp"),
            )
            .expect("create dpcon");
        assert_eq!(obj, ObjectRef::new(Family::Dpcon, 0));
        assert_eq!(
            mc.runner().calls()[0],
            vec![
                "--script",
                "dpcon",
                "create",
                "--num-priorities=2",
                "--container=dprc.1"
            ]
        );
    }

    #[test]
    fn dpio_create_renders_channel_mode_and_priorities() {
        // dpio carries `--channel-mode` + `--num-priorities`; the mode is dead in the
        // kernel (DPIO-I3) but still rendered.
        let runner = ScriptedRunner::new(vec![
            (
                "--script dpio create --channel-mode=DPIO_LOCAL_CHANNEL --container=dprc.1 \
                 --num-priorities=8",
                ok("dpio.0\n"),
            ),
            ("dprc assign dprc.1 --object=dpio.0 --plugged=1", ok("")),
            ("dprc set-label dpio.0 --label=vpp", ok("")),
        ]);
        let mc = RestoolMc::with_runner(runner, DprcId::new(1));
        let cfg = DpioCfg {
            mode: ChannelMode::LocalChannel,
            priorities: Priorities::new(8).expect("8 is in 1..=8"),
        };
        let obj = mc
            .dpio_create(None, cfg, &ConstructName::from("vpp"))
            .expect("create dpio");
        assert_eq!(obj, ObjectRef::new(Family::Dpio, 0));
        assert_eq!(
            mc.runner().calls()[0],
            vec![
                "--script",
                "dpio",
                "create",
                "--channel-mode=DPIO_LOCAL_CHANNEL",
                "--container=dprc.1",
                "--num-priorities=8"
            ]
        );
    }

    #[test]
    fn dpio_create_renders_no_channel_mode() {
        // DPIO_NO_CHANNEL still sends `--num-priorities` (the baseline quirk; DPIO-I3).
        let runner = ScriptedRunner::new(vec![
            (
                "--script dpio create --channel-mode=DPIO_NO_CHANNEL --container=dprc.1 \
                 --num-priorities=8",
                ok("dpio.0\n"),
            ),
            ("dprc assign dprc.1 --object=dpio.0 --plugged=1", ok("")),
            ("dprc set-label dpio.0 --label=vpp", ok("")),
        ]);
        let mc = RestoolMc::with_runner(runner, DprcId::new(1));
        let cfg = DpioCfg {
            mode: ChannelMode::NoChannel,
            priorities: Priorities::new(8).expect("8 is in 1..=8"),
        };
        mc.dpio_create(None, cfg, &ConstructName::from("vpp"))
            .expect("create dpio");
        assert!(mc.runner().calls()[0].contains(&"--channel-mode=DPIO_NO_CHANNEL".to_owned()));
    }

    #[test]
    fn pool_destroy_renders_family_destroy_then_sync() {
        // `<family> destroy <obj>` then a bus sync — the dpni destroy precedent.
        let runner =
            ScriptedRunner::new(vec![("dpbp destroy dpbp.3", ok("")), ("dprc sync", ok(""))]);
        let mc = RestoolMc::with_runner(runner, DprcId::new(1));
        mc.pool_destroy(&ObjectRef::new(Family::Dpbp, 3))
            .expect("destroy");
        let calls = mc.runner().calls();
        assert_eq!(calls[0], vec!["dpbp", "destroy", "dpbp.3"]);
        assert_eq!(calls[1], vec!["dprc", "sync"]);
    }

    #[test]
    fn observe_pool_filters_to_family_and_reports_raw_labels() {
        // Read-back is the only observation: each `family` row surfaces verbatim, empty
        // label ⇒ None (DPL), a set label ⇒ Some(raw); other families are filtered out.
        let show = dprc_show(&[
            "dpbp.0                          unplugged",
            "dpbp.1          vpp             plugged",
            "dpcon.2         vpp             plugged",
            "dpmac.7                         plugged",
        ]);
        let runner = ScriptedRunner::canned(&[("dprc show dprc.1", &show)]);
        let mc = RestoolMc::with_runner(runner, DprcId::new(1));
        let rows = mc.observe_pool(None, Family::Dpbp).expect("observe pool");
        assert_eq!(
            rows,
            vec![
                ObservedPoolObject {
                    object: ObjectRef::new(Family::Dpbp, 0),
                    label: RawLabel::from(""),
                    plugged: false,
                    drawn: false,
                },
                ObservedPoolObject {
                    object: ObjectRef::new(Family::Dpbp, 1),
                    label: RawLabel::from("vpp"),
                    plugged: true,
                    drawn: false,
                },
            ]
        );
    }

    // nested-cli task 4.1.1: every family's rows from one `dprc show`, the same rows one
    // pool read per family gives once grouped by family.
    #[test]
    fn observe_objects_lists_every_family_in_one_show() {
        let show = dprc_show(&[
            "dpbp.0                          unplugged",
            "dpcon.2         vpp             plugged",
            "dpbp.1          vpp             plugged",
            "dpmac.7                         plugged",
        ]);
        let runner = ScriptedRunner::canned(&[("dprc show dprc.1", &show)]);
        let mc = RestoolMc::with_runner(runner, DprcId::new(1));
        let mut rows = mc.observe_objects(None).expect("observe objects");
        assert_eq!(mc.runner().calls(), vec![vec!["dprc", "show", "dprc.1"]]);
        let listed: Vec<ObjectRef> = rows.iter().map(|row| row.object).collect();
        assert_eq!(
            listed,
            vec![
                ObjectRef::new(Family::Dpbp, 0),
                ObjectRef::new(Family::Dpcon, 2),
                ObjectRef::new(Family::Dpbp, 1),
                ObjectRef::new(Family::Dpmac, 7),
            ]
        );
        rows.sort_by_key(|row| row.object.family());
        let per_family: Vec<ObservedPoolObject> = ALL_FAMILIES
            .into_iter()
            .flat_map(|family| mc.observe_pool(None, family).expect("observe pool"))
            .collect();
        assert_eq!(rows, per_family);
    }

    // The typed funnel comes free on every pool verb through `run_verb` — the three
    // refusal shapes stay distinct (mirrors the dpni-chain funnel tests).
    #[test]
    fn pool_verb_mc_status_refusal_carries_the_raw_status() {
        // A driver-bound dpbp destroy bounces with an MC status (`docs/baseline/dpbp.md`).
        let runner = ScriptedRunner::new(vec![(
            "dpbp destroy dpbp.3",
            refused("MC error: Device is busy (status 0xa)"),
        )]);
        let mc = RestoolMc::with_runner(runner, DprcId::new(1));
        assert!(matches!(
            mc.pool_destroy(&ObjectRef::new(Family::Dpbp, 3))
                .expect_err("busy"),
            Error::McStatus { status: 0xa }
        ));
    }

    #[test]
    fn pool_verb_client_guard_is_a_distinct_typed_error() {
        let runner = ScriptedRunner::new(vec![(
            "dpbp destroy dpbp.3",
            refused("error: cannot destroy dpbp.3 because it is currently in plugged state"),
        )]);
        let mc = RestoolMc::with_runner(runner, DprcId::new(1));
        match mc
            .pool_destroy(&ObjectRef::new(Family::Dpbp, 3))
            .expect_err("guard")
        {
            Error::RestoolGuard { detail } => assert!(detail.contains("plugged state")),
            other => panic!("expected RestoolGuard, got {other:?}"),
        }
    }

    #[test]
    fn pool_verb_signal_death_is_a_backend_error() {
        let killed = RunOutcome {
            stdout: String::new(),
            stderr: String::new(),
            code: None,
        };
        let mc = RestoolMc::with_runner(
            ScriptedRunner::new(vec![("dpbp destroy dpbp.3", killed)]),
            DprcId::new(1),
        );
        assert!(matches!(
            mc.pool_destroy(&ObjectRef::new(Family::Dpbp, 3))
                .expect_err("signal death"),
            Error::Backend(_)
        ));
    }

    // ---- dpseci create/read paths (dpseci-typestate task 3.2; bead dpaa2-controlplane-lbk.7) ----

    /// The 3-queue `HAS_CG` plan the derivation emits (dpseci-typestate design D3).
    fn three_queue_has_cg() -> DpseciCfg {
        DpseciCfg::new(
            dpseci::OptionMask::empty().with_flag(dpseci::DpseciOpt::HasCg),
            3,
            vec![2, 2, 2],
        )
        .expect("3 queues, all-2 priorities, HAS_CG — in the restool envelope")
    }

    #[test]
    fn dpseci_create_args_render_the_three_queue_has_cg_plan() {
        // The acceptance render: --num-queues=3 --priorities=2,2,2 --options=0x20 + container.
        // HAS_CG = 0x20 (restool/mc_v10/fsl_dpseci.h:61); all-2 is the deployed profile (dpseci-typestate design D3).
        assert_eq!(
            dpseci_create_args(&three_queue_has_cg(), "dprc.5"),
            vec![
                "--script",
                "dpseci",
                "create",
                "--num-queues=3",
                "--priorities=2,2,2",
                "--options=0x20",
                "--container=dprc.5",
            ]
        );
    }

    #[test]
    fn dpseci_create_args_omit_options_when_the_mask_is_empty() {
        // An empty mask sends no --options flag; --num-queues/--priorities are mandatory.
        let cfg = DpseciCfg::new(dpseci::OptionMask::empty(), 2, vec![2, 2]).unwrap();
        let args = dpseci_create_args(&cfg, "dprc.1");
        assert!(!args.iter().any(|a| a.starts_with("--options")));
        assert!(args.contains(&"--priorities=2,2".to_owned()));
        assert!(args.contains(&"--num-queues=2".to_owned()));
    }

    // The decode reads what restool's print of the mask parses to: the restool default
    // (IRQ_CFG beside the three create bits) drops IRQ_CFG, and an unnamed bit blanks all.
    #[test]
    fn dprc_options_decode_as_restool_prints_them() {
        let printed = "dprc options: 0x47\n\tDPRC_CFG_OPT_SPAWN_ALLOWED\n\tDPRC_CFG_OPT_ALLOC_ALLOWED\n\
                       \tDPRC_CFG_OPT_OBJ_CREATE_ALLOWED\n\tDPRC_CFG_OPT_IRQ_CFG_ALLOWED\n";
        assert_eq!(
            decode_dprc_options(0x47),
            parse::parse_dprc_info(printed).unwrap()
        );
        assert_eq!(decode_dprc_options(0x47), dprc::Options::DEFAULT);
        assert!(decode_dprc_options(0x8).topology_changes);
        let unrecognized = "dprc options: 0x101\n\tUnrecognized options found...\n";
        assert_eq!(
            decode_dprc_options(0x101),
            parse::parse_dprc_info(unrecognized).unwrap()
        );
        assert!(!decode_dprc_options(0x101).spawn);
    }

    #[test]
    fn dprc_create_masks_read_back_as_their_options() {
        assert_eq!(dprc_options_mask(dprc::Options::DEFAULT), 0x47);
        let open = dprc::Options {
            topology_changes: true,
            ..dprc::Options::DEFAULT
        };
        for options in [dprc::Options::DEFAULT, open] {
            assert_eq!(decode_dprc_options(dprc_options_mask(options)), options);
        }
    }

    #[test]
    fn dpseci_options_mask_folds_and_decodes_the_named_bits() {
        // fsl_dpseci.h: HAS_CG 0x20, HAS_OPR 0x40, OPR_SHARED 0x80.
        let all = dpseci::OptionMask::empty()
            .with_flag(dpseci::DpseciOpt::HasCg)
            .with_flag(dpseci::DpseciOpt::HasOpr)
            .with_flag(dpseci::DpseciOpt::OprShared);
        assert_eq!(dpseci_options_mask(&all), 0xe0);
        assert_eq!(decode_dpseci_options(0xe0), all);
        assert_eq!(
            decode_dpseci_options(0x20),
            dpseci::OptionMask::empty().with_flag(dpseci::DpseciOpt::HasCg)
        );
        // A bit outside the vocabulary (0x100) is attributed by value and round-trips (dpseci-hardening design D1).
        let decoded = decode_dpseci_options(0x120);
        assert!(decoded.contains(dpseci::DpseciOpt::HasCg));
        assert!(decoded.contains_escape(dpseci::RawEscape::new(0x100)));
        assert_eq!(decoded.escapes().len(), 1);
        assert_eq!(dpseci_options_mask(&decoded), 0x120);
        assert_eq!(decode_dpseci_options(0), dpseci::OptionMask::empty());
    }

    #[test]
    fn map_dpseci_attributes_decodes_has_cg_and_folds_the_version() {
        // GET_ATTR decodes the options mask; GET_API_VERSION folds in from the same session.
        let obs = map_dpseci_attributes(
            DpseciAttributes {
                id: 5,
                num_tx_queues: 16,
                num_rx_queues: 16,
                options: 0x20,
            },
            ApiVersion { major: 5, minor: 4 },
        );
        assert_eq!(obs.id, 5);
        assert_eq!(obs.num_tx_queues, 16);
        assert_eq!(obs.num_rx_queues, 16);
        assert_eq!((obs.api_major, obs.api_minor), (5, 4));
        assert!(obs.options.contains(dpseci::DpseciOpt::HasCg));
    }

    #[test]
    fn portal_read_is_unobservable_on_a_missing_node() {
        // No /dev access needed: a nonexistent node is the unavailable-portal arm (dpseci-typestate design D5).
        // The GET_API_VERSION leg rides the same session, so it shares this arm.
        let out = read_dpseci_over_portal("/dev/dprc.nonexistent-dpseci-fixture", 0)
            .expect("a missing node is unobservable, never an error");
        assert!(matches!(out, DpseciReadout::Unobservable { .. }), "{out:?}");
    }

    #[test]
    fn observe_dpseci_info_parses_queues_and_priorities() {
        // The restool-witnessable half: print_dpseci_attr order, no options line (DPSECI-I3).
        let body = "dpseci id: 4\nplugged state: plugged\nnumber of transmit queues: 3\n\
                    number of receive queues: 3\ntx priorities: 2,2,2\n";
        let runner = ScriptedRunner::canned(&[("dpseci info dpseci.4", body)]);
        let mc = RestoolMc::with_runner(runner, DprcId::new(1));
        let info = mc
            .observe_dpseci_info(&ObjectRef::new(Family::Dpseci, 4))
            .expect("info parse");
        assert_eq!(info.num_tx_queues, Some(3));
        assert_eq!(info.num_rx_queues, Some(3));
        assert_eq!(info.tx_priorities, vec![2, 2, 2]);
        assert_eq!(mc.runner().calls()[0], vec!["dpseci", "info", "dpseci.4"]);
    }

    #[test]
    fn observe_dpseci_reads_info_and_honest_unknown_portal() {
        // The seam folds the info half with the portal half; a container whose /dev node is
        // absent reads the honest-unknown portal arm, never an error (dpseci-typestate task 4.1).
        let body = "dpseci id: 4\nnumber of transmit queues: 3\nnumber of receive queues: 3\n\
                    tx priorities: 2,2,2\n";
        let runner = ScriptedRunner::canned(&[("dpseci info dpseci.4", body)]);
        let mc = RestoolMc::with_runner(runner, DprcId::new(1));
        let detail = mc
            .observe_dpseci(DprcId::new(64999), ObjectRef::new(Family::Dpseci, 4))
            .expect("detail; absent portal is unobservable, not an error");
        assert_eq!(detail.num_tx_queues, Some(3));
        assert_eq!(detail.tx_priorities, vec![2, 2, 2]);
        assert!(
            matches!(detail.portal, DpseciPortalReadout::Unobservable { .. }),
            "{:?}",
            detail.portal
        );
    }

    #[test]
    fn observe_dpseci_reads_a_child_resident_over_the_root_portal() {
        // A child-resident dpseci reads over the root node, witnessed by the path the failed
        // open names — a sentinel root that cannot exist (dpseci-typestate design D5; V-DPSECI-3 rev 1 sitting).
        let body = "dpseci id: 4\nnumber of transmit queues: 3\nnumber of receive queues: 3\n\
                    tx priorities: 2,2,2\n";
        let runner = ScriptedRunner::canned(&[("dpseci info dpseci.4", body)]);
        let mc = RestoolMc::with_runner(runner, DprcId::new(64998));
        let detail = mc
            .observe_dpseci(DprcId::new(2), ObjectRef::new(Family::Dpseci, 4))
            .expect("absent portal is unobservable, not an error");
        let DpseciPortalReadout::Unobservable { reason } = detail.portal else {
            panic!("expected unobservable, got {:?}", detail.portal);
        };
        assert!(
            reason.contains("/dev/dprc.64998"),
            "read must ride the root node: {reason}"
        );
        assert!(
            !reason.contains("/dev/dprc.2"),
            "read must not ride the child node: {reason}"
        );
    }

    #[test]
    fn create_dpseci_in_renders_create_then_plug_then_stamp() {
        let runner = ScriptedRunner::new(vec![
            (
                "--script dpseci create --num-queues=3 --priorities=2,2,2 --options=0x20 \
                 --container=dprc.5",
                ok("dpseci.4\n"),
            ),
            ("dprc assign dprc.5 --object=dpseci.4 --plugged=1", ok("")),
            ("dprc set-label dpseci.4 --label=vpp", ok("")),
        ]);
        let mc = RestoolMc::with_runner(runner, DprcId::new(1));
        let obj = mc
            .create_dpseci_in(
                Some(DprcId::new(5)),
                &three_queue_has_cg(),
                &ConstructName::from("vpp"),
            )
            .expect("create dpseci");
        assert_eq!(obj, ObjectRef::new(Family::Dpseci, 4));
        let calls = mc.runner().calls();
        assert_eq!(
            calls[0],
            vec![
                "--script",
                "dpseci",
                "create",
                "--num-queues=3",
                "--priorities=2,2,2",
                "--options=0x20",
                "--container=dprc.5"
            ]
        );
        assert_eq!(
            calls[1],
            vec![
                "dprc",
                "assign",
                "dprc.5",
                "--object=dpseci.4",
                "--plugged=1"
            ]
        );
        assert_eq!(
            calls[2],
            vec!["dprc", "set-label", "dpseci.4", "--label=vpp"]
        );
    }

    #[test]
    fn destroy_dpseci_verifies_absence_by_presence_readback() {
        // Exit 0 is not the verdict: a dprc show with no dpseci row confirms destruction.
        let empty = dprc_show(&["dpbp.0                          unplugged"]);
        let runner = ScriptedRunner::new(vec![
            ("dpseci destroy dpseci.4", ok("dpseci.4 is destroyed\n")),
            ("dprc sync", ok("")),
            ("dprc show dprc.5", ok(&empty)),
        ]);
        let mc = RestoolMc::with_runner(runner, DprcId::new(1));
        mc.destroy_dpseci(Some(DprcId::new(5)), &ObjectRef::new(Family::Dpseci, 4))
            .expect("destroy verified by presence");
    }

    #[test]
    fn destroy_dpseci_errors_when_the_object_survives_a_success_report() {
        // The child-container silent failure: exit 0 but the object is still listed.
        let still = dprc_show(&["dpseci.4        vpp             plugged"]);
        let runner = ScriptedRunner::new(vec![
            ("dpseci destroy dpseci.4", ok("dpseci.4 is destroyed\n")),
            ("dprc sync", ok("")),
            ("dprc show dprc.5", ok(&still)),
        ]);
        let mc = RestoolMc::with_runner(runner, DprcId::new(1));
        let err = mc
            .destroy_dpseci(Some(DprcId::new(5)), &ObjectRef::new(Family::Dpseci, 4))
            .expect_err("object survived the destroy");
        assert!(matches!(err, Error::Backend(_)), "got {err:?}");
    }

    #[test]
    fn destroy_dpseci_driver_bound_is_a_typed_mc_status() {
        // A driver-bound dpseci bounces -EBUSY through the run_verb funnel before any
        // presence read — the dpni/pool destroy precedent (the typed refusal shape).
        let runner = ScriptedRunner::new(vec![(
            "dpseci destroy dpseci.4",
            refused("MC error: Device is busy (status 0xa)"),
        )]);
        let mc = RestoolMc::with_runner(runner, DprcId::new(1));
        assert!(matches!(
            mc.destroy_dpseci(Some(DprcId::new(5)), &ObjectRef::new(Family::Dpseci, 4))
                .expect_err("busy"),
            Error::McStatus { status: 0xa }
        ));
    }

    // ---- dpsw create/destroy/info paths (dpsw-typestate task 4.1; bead dpaa2-controlplane-dbf.12) ----

    /// A kernel-bindable dpsw create block (`dpsw.qnt` `BINDABLE_CFG`): 2 ports, `PER_FDB`
    /// flooding and broadcast, `max_fdbs` covering `num_ifs` — varied only by its option set so a
    /// render test can isolate the `--options` flag.
    fn dpsw_cfg(options: BTreeSet<DpswOpt>) -> DpswCfg {
        use dpaa2_api::families::dpsw::{
            DpswCreate, FdbAgingTime, MaxFdbEntries, MaxFdbMcGroups, MaxFdbs, MaxVlans, NumIfs,
        };
        DpswCfg::new(DpswCreate {
            num_ifs: NumIfs::new(2).unwrap(),
            options,
            max_vlans: MaxVlans::new(16).unwrap(),
            max_fdbs: MaxFdbs::new(2).unwrap(),
            max_fdb_entries: MaxFdbEntries::new(1024).unwrap(),
            fdb_aging_time: FdbAgingTime::new(300).unwrap(),
            max_fdb_mc_groups: MaxFdbMcGroups::new(32).unwrap(),
            mem_size: 0,
            component_type: ComponentType::CVlan,
            flooding_cfg: FloodingCfg::PerFdb,
            broadcast_cfg: BroadcastCfg::PerFdb,
            max_meters_per_if: 0,
        })
        .expect("the 2-port PER_FDB shape is kernel-bindable")
    }

    #[test]
    fn build_dpsw_create_args_render_the_bindable_block_field_for_field() {
        // The acceptance render: every DpswCfg-exposed field gets its flag with the exact
        // restool token. FLOODING_DIS=0x1 | BP_PER_IF=0x80 = 0x81 (restool/mc_v10/fsl_dpsw.h);
        // the full DPSW_* enum tokens are what restool's strcmp parsers accept (dpsw_commands.c).
        let mut opts = BTreeSet::new();
        opts.insert(DpswOpt::FloodingDis);
        opts.insert(DpswOpt::BpPerIf);
        assert_eq!(
            build_dpsw_create_args(&dpsw_cfg(opts), "dprc.5"),
            vec![
                "--script",
                "dpsw",
                "create",
                "--num-ifs=2",
                "--options=0x81",
                "--max-vlans=16",
                "--max-fdbs=2",
                "--max-fdb-entries=1024",
                "--fdb-aging-time=300",
                "--max-fdb-mc-groups=32",
                "--component-type=DPSW_COMPONENT_TYPE_C_VLAN",
                "--flooding-cfg=DPSW_FLOODING_PER_FDB",
                "--broadcast-cfg=DPSW_BROADCAST_PER_FDB",
                "--container=dprc.5",
            ]
        );
    }

    #[test]
    fn build_dpsw_create_args_omit_options_when_the_set_is_empty() {
        // An empty option set sends no --options flag (the dpseci_create_args precedent); the
        // remaining counts and modes still render verbatim.
        let args = build_dpsw_create_args(&dpsw_cfg(BTreeSet::new()), "dprc.1");
        assert!(!args.iter().any(|a| a.starts_with("--options")));
        assert!(args.contains(&"--num-ifs=2".to_owned()));
        assert!(args.contains(&"--component-type=DPSW_COMPONENT_TYPE_C_VLAN".to_owned()));
        assert!(args.contains(&"--container=dprc.1".to_owned()));
    }

    #[test]
    fn create_dpsw_in_renders_create_then_stamp_without_plugging() {
        let runner = ScriptedRunner::new(vec![
            (
                "--script dpsw create --num-ifs=2 --max-vlans=16 --max-fdbs=2 \
                 --max-fdb-entries=1024 --fdb-aging-time=300 --max-fdb-mc-groups=32 \
                 --component-type=DPSW_COMPONENT_TYPE_C_VLAN \
                 --flooding-cfg=DPSW_FLOODING_PER_FDB \
                 --broadcast-cfg=DPSW_BROADCAST_PER_FDB --container=dprc.5",
                ok("dpsw.7\n"),
            ),
            ("dprc set-label dpsw.7 --label=switch0", ok("")),
        ]);
        let mc = RestoolMc::with_runner(runner, DprcId::new(1));
        let obj = mc
            .create_dpsw_in(
                Some(DprcId::new(5)),
                &dpsw_cfg(BTreeSet::new()),
                &ConstructName::from("switch0"),
            )
            .expect("create dpsw");
        assert_eq!(obj, ObjectRef::new(Family::Dpsw, 7));
        let calls = mc.runner().calls();
        assert_eq!(calls.len(), 2, "create then stamp, no plug in between");
        assert_eq!(
            calls[1],
            vec!["dprc", "set-label", "dpsw.7", "--label=switch0"]
        );
        assert!(
            !calls.iter().any(|c| c.contains(&"assign".to_owned())),
            "the dpsw verb must not plug"
        );
    }

    #[test]
    fn destroy_dpsw_errors_when_the_object_survives_a_success_report() {
        // The child-container silent failure (`docs/baseline/dpsw.md` "Silent-failure notes"):
        // exit 0 but the dpsw is still listed — re-observation is the only verdict.
        let still = dprc_show(&["dpsw.7          switch0         plugged"]);
        let runner = ScriptedRunner::new(vec![
            ("dpsw destroy dpsw.7", ok("dpsw.7 is destroyed\n")),
            ("dprc sync", ok("")),
            ("dprc show dprc.5", ok(&still)),
        ]);
        let mc = RestoolMc::with_runner(runner, DprcId::new(1));
        let err = mc
            .destroy_dpsw(Some(DprcId::new(5)), &ObjectRef::new(Family::Dpsw, 7))
            .expect_err("object survived the destroy");
        assert!(matches!(err, Error::Backend(_)), "got {err:?}");
    }

    #[test]
    fn observe_dpsw_info_holds_the_spawn_lines_raw() {
        // The 4.1 raw drive: id is typed, every line is kept verbatim (dpsw-typestate task 4.2
        // consumes them).
        let body = "dpsw version: 8.13\ndpsw id: 7\nplugged state: plugged\n\
                    number of interfaces: 2\n";
        let runner = ScriptedRunner::canned(&[("dpsw info dpsw.7", body)]);
        let mc = RestoolMc::with_runner(runner, DprcId::new(1));
        let info = mc
            .observe_dpsw_info(&ObjectRef::new(Family::Dpsw, 7))
            .expect("info parse");
        assert_eq!(info.id, Some(7));
        assert_eq!(info.lines, body.lines().collect::<Vec<_>>());
        assert_eq!(mc.runner().calls()[0], vec!["dpsw", "info", "dpsw.7"]);
    }

    // ---- dpdmux create/destroy/info paths (dpdmux-typestate task 5.1; bead dpaa2-controlplane-17y.13) ----

    #[test]
    fn build_dpdmux_create_args_render_the_kernel_block_field_for_field() {
        // VEB pinned, full DPDMUX_METHOD_* token, container last; nothing outside the
        // baseline verb table (mc-backend "The create payload stays inside the pinned surface").
        let args = build_dpdmux_create_args(&dpdmux::KERNEL_CFG, "dprc.5");
        assert_eq!(
            args,
            vec![
                "--script",
                "dpdmux",
                "create",
                "--num-ifs=1",
                "--options=DPDMUX_OPT_BRIDGE_EN",
                "--method=DPDMUX_METHOD_MAC",
                "--default-if=0",
                "--max-dmat-entries=64",
                "--max-mc-groups=32",
                "--container=dprc.5",
            ]
        );
        for banned in ["--custom-key-size", "--manip", "--mem-size"] {
            assert!(
                !args.iter().any(|a| a.contains(banned)),
                "{banned} rendered"
            );
        }
    }

    #[test]
    fn build_dpdmux_create_args_drop_custom_key_size_even_when_the_cfg_sends_it() {
        // DPDMUX-I6: presence alone fires restool's V5 gate, so the adapter never sends it.
        let cfg = dpdmux::DpdmuxCfg {
            method: dpdmux::Method::Custom,
            sends_custom_key_size: true,
            ..dpdmux::KERNEL_CFG
        };
        let args = build_dpdmux_create_args(&cfg, "dprc.1");
        assert!(!args.iter().any(|a| a.contains("--custom-key-size")));
        assert!(args.contains(&"--method=DPDMUX_METHOD_CUSTOM".to_owned()));
    }

    #[test]
    fn create_dpdmux_in_renders_create_then_stamp_without_plugging() {
        let runner = ScriptedRunner::new(vec![
            (
                "--script dpdmux create --num-ifs=1 --options=DPDMUX_OPT_BRIDGE_EN \
                 --method=DPDMUX_METHOD_MAC --default-if=0 --max-dmat-entries=64 \
                 --max-mc-groups=32 --container=dprc.5",
                ok("dpdmux.3\n"),
            ),
            ("dprc set-label dpdmux.3 --label=mux0", ok("")),
        ]);
        let mc = RestoolMc::with_runner(runner, DprcId::new(1));
        let obj = mc
            .create_dpdmux_in(
                Some(DprcId::new(5)),
                &dpdmux::KERNEL_CFG,
                &ConstructName::from("mux0"),
            )
            .expect("create dpdmux");
        assert_eq!(obj, ObjectRef::new(Family::Dpdmux, 3));
        let calls = mc.runner().calls();
        assert_eq!(calls.len(), 2, "create then stamp, no plug in between");
        assert_eq!(
            calls[1],
            vec!["dprc", "set-label", "dpdmux.3", "--label=mux0"]
        );
        assert!(
            !calls.iter().any(|c| c.contains(&"assign".to_owned())),
            "the dpdmux verb must not plug"
        );
    }

    #[test]
    fn destroy_dpdmux_errors_when_the_object_survives_a_success_report() {
        // DPDMUX-I7 (`docs/baseline/dpdmux.md` "Silent-failure notes"): exit 0 but the
        // dpdmux is still listed — re-observation is the only verdict.
        let still = dprc_show(&["dpdmux.3        mux0            plugged"]);
        let runner = ScriptedRunner::new(vec![
            ("dpdmux destroy dpdmux.3", ok("dpdmux.3 is destroyed\n")),
            ("dprc sync", ok("")),
            ("dprc show dprc.5", ok(&still)),
        ]);
        let mc = RestoolMc::with_runner(runner, DprcId::new(1));
        let err = mc
            .destroy_dpdmux(Some(DprcId::new(5)), &ObjectRef::new(Family::Dpdmux, 3))
            .expect_err("object survived the destroy");
        assert!(matches!(err, Error::Backend(_)), "got {err:?}");
    }

    #[test]
    fn observe_dpdmux_info_holds_the_spawn_lines_raw() {
        // The 5.1 raw drive: id is typed (`dpdmux id:`, restool/dpdmux_commands.c:557), every
        // line is kept verbatim (dpdmux-typestate task 5.2 consumes them).
        let body = "dpdmux version: 6.11\ndpdmux id: 3\nplugged state: plugged\n\
                    number of interfaces (excluding the uplink interface): 1\n";
        let runner = ScriptedRunner::canned(&[("dpdmux info dpdmux.3", body)]);
        let mc = RestoolMc::with_runner(runner, DprcId::new(1));
        let info = mc
            .observe_dpdmux_info(&ObjectRef::new(Family::Dpdmux, 3))
            .expect("info parse");
        assert_eq!(info.id, Some(3));
        assert_eq!(info.lines, body.lines().collect::<Vec<_>>());
        assert_eq!(mc.runner().calls()[0], vec!["dpdmux", "info", "dpdmux.3"]);
    }

    // ---- dpsw info typed parse + assembly (dpsw-typestate task 4.2; bead dpaa2-controlplane-dbf.13) ----

    /// One `interface N:` block with `n` counter rows, tab-indented as restool prints it.
    fn dpsw_if_block(idx: u32, connection: &str, link: &str, n: usize) -> String {
        let mut s = format!(
            "interface {idx}:\n\tconnection: {connection}\n\tlink state: {link}\n\
             \tTaildrop enabled: false\n\tTaildrop units: BUFFERS\n\tTaildrop threshold: 192\n\
             \tmax frame length: 1536\n"
        );
        for name in DPSW_COUNTERS.iter().take(n) {
            s.push('\t');
            s.push_str(name);
            s.push_str(": 0\n");
        }
        s
    }

    /// The V-DPSW-4 capture verbatim (`results/V-DPSW-4-rev1/refusal-dpsw-info.txt`): two
    /// interfaces, 13 counters each, options mask 0, every attribute line present.
    fn v_dpsw_4_capture() -> String {
        format!(
            "dpsw version: 8.13\ndpsw id: 0\nplugged state: plugged\nendpoints:\n{}{}\
             dpsw_attr.options value is: 0\nmax VLANs: 8\nmax FDBs: 8\nmax FDB entries: 64\n\
             FDB aging time: 256\nmax FDB MC groups: 8\nframe storage memory size: 768\n\
             number of interfaces: 2\ncurrent number of VLANs: 1\ncurrent number of FDBs: 1\n\
             component_type: DPSW_COMPONENT_TYPE_C_VLAN\nflooding cfg: DPSW_FLOODING_PER_VLAN\n\
             broadcast cfg: DPSW_BROADCAST_PER_OBJECT\n",
            dpsw_if_block(0, "dpmac.5", "down", 13),
            dpsw_if_block(1, "none", "n/a", 13),
        )
    }

    #[test]
    fn dpsw_detail_parses_the_v_dpsw_4_capture() {
        let detail = assemble_dpsw_detail(&parse::parse_dpsw_info(&v_dpsw_4_capture()));
        // Attribute lines decoded to the typed vocabulary, including the display-only mem_size.
        assert_eq!(detail.num_ifs.map(NumIfs::get), Some(2));
        assert_eq!(detail.max_vlans.map(MaxVlans::get), Some(8));
        assert_eq!(detail.max_fdbs.map(MaxFdbs::get), Some(8));
        assert_eq!(detail.max_fdb_entries.map(MaxFdbEntries::get), Some(64));
        assert_eq!(detail.fdb_aging_time.map(FdbAgingTime::get), Some(256));
        assert_eq!(detail.max_fdb_mc_groups.map(MaxFdbMcGroups::get), Some(8));
        assert_eq!(detail.mem_size, Some(768));
        assert_eq!(detail.component_type, Some(ComponentType::CVlan));
        assert_eq!(detail.flooding_cfg, Some(FloodingCfg::PerVlan));
        assert_eq!(detail.broadcast_cfg, Some(BroadcastCfg::PerObject));
        // Options mask 0 decodes to the empty named set, no escape.
        let opts = detail.options.expect("options line present");
        assert!(opts.named().is_empty() && opts.escapes().is_empty());
        // Interface 0: connected uplink, link down, 13 Known counters.
        let if0 = &detail.ifaces[&0];
        assert_eq!(
            if0.face,
            DpswIfFace::Connected(ObjectRef::new(Family::Dpmac, 5))
        );
        assert_eq!(if0.link, Some(IfLinkState::Down));
        assert_eq!(if0.max_frame_length, Some(1536));
        assert_eq!(if0.taildrop.as_ref().map(|t| t.threshold), Some(192));
        assert_eq!(if0.counters.rows().len(), 13);
        assert!(
            if0.counters
                .rows()
                .iter()
                .all(|(_, r)| matches!(r, DpswCounterRead::Known(0)))
        );
        // Interface 1: explicitly disconnected, link n/a.
        let if1 = &detail.ifaces[&1];
        assert_eq!(if1.face, DpswIfFace::Disconnected);
        assert_eq!(if1.link, Some(IfLinkState::NotApplicable));
        assert_eq!(if1.counters.rows().len(), 13);
    }

    #[test]
    fn truncated_counter_list_stays_honest() {
        // Spec scenario "A truncated counter list stays honest": the capture is cut after 5 of
        // interface 0's counters — the read rows are carried Known, the rest typed Unread, no zeros.
        let cut = format!(
            "dpsw version: 8.13\ndpsw id: 0\nplugged state: plugged\nendpoints:\n{}",
            dpsw_if_block(0, "dpmac.5", "down", 5),
        );
        let detail = assemble_dpsw_detail(&parse::parse_dpsw_info(&cut));
        let rows = detail.ifaces[&0].counters.rows();
        assert_eq!(rows.len(), 13);
        for (i, (_, read)) in rows.iter().enumerate() {
            if i < 5 {
                assert_eq!(*read, DpswCounterRead::Known(0));
            } else {
                assert_eq!(*read, DpswCounterRead::Unread);
            }
        }
        // The attribute lines past the cut stay honest unknowns, never defaulted.
        assert_eq!(detail.num_ifs, None);
        assert_eq!(detail.options, None);
    }

    #[test]
    fn missing_connection_line_is_unobservable() {
        // A port block with no connection line reads Unobservable, never Disconnected (DPSW-I7).
        let body = "endpoints:\ninterface 0:\n\tlink state: down\n\tmax frame length: 1536\n";
        let detail = assemble_dpsw_detail(&parse::parse_dpsw_info(body));
        assert_eq!(detail.ifaces[&0].face, DpswIfFace::Unobservable);
    }

    #[test]
    fn absent_options_line_leaves_options_none() {
        // mc-backend spec: an absent options line decodes to None, never the empty set.
        let body = "endpoints:\nnumber of interfaces: 2\n";
        let detail = assemble_dpsw_detail(&parse::parse_dpsw_info(body));
        assert_eq!(detail.options, None);
    }

    #[test]
    fn unknown_option_bit_rides_as_an_attributed_escape() {
        // dpseci-hardening design D1: a bit outside the named vocabulary (0x200) rides as a
        // per-bit escape, never merged into the named flags; CtrlIfDis (0x10) round-trips.
        let opts = decode_dpsw_options(0x210);
        assert!(opts.named().contains(&DpswOpt::CtrlIfDis));
        assert!(opts.escapes().contains(&DpswRawEscape::new(0x200)));
        // Through the assembly, the options line carries the escape for display.
        let body =
            "endpoints:\ninterface 0:\n\tconnection: none\ndpsw_attr.options value is: 0x200\n";
        let detail = assemble_dpsw_detail(&parse::parse_dpsw_info(body));
        let o = detail.options.expect("options line present");
        assert!(o.escapes().contains(&DpswRawEscape::new(0x200)));
    }

    #[test]
    fn converged_broadcast_reads_the_typod_print_token() {
        // restool's print path emits the typo'd DPSW_BRODCAST_PER_FDB for PER_FDB
        // (dpsw_commands.c:618-619); a kernel-bindable board dpsw (DPSW-I1) reads it back, so it
        // decodes to PerFdb, never None — else the census is permanently unobservable on the only
        // shape we create (results/V-DPSW-1-rev2/step-3-probe-0.txt).
        assert_eq!(
            decode_broadcast_cfg("DPSW_BRODCAST_PER_FDB"),
            Some(BroadcastCfg::PerFdb)
        );
        assert_eq!(
            decode_broadcast_cfg("DPSW_BROADCAST_PER_FDB"),
            Some(BroadcastCfg::PerFdb)
        );
        // Through the assembly, the V-DPSW-1 full print (PER_FDB shape) decodes typed both ways.
        let capture = format!(
            "dpsw version: 8.13\ndpsw id: 0\nplugged state: unplugged\nendpoints:\n{}{}\
             dpsw_attr.options value is: 0\nmax VLANs: 8\nmax FDBs: 8\nmax FDB entries: 64\n\
             FDB aging time: 256\nmax FDB MC groups: 8\nframe storage memory size: 768\n\
             number of interfaces: 2\ncurrent number of VLANs: 1\ncurrent number of FDBs: 1\n\
             component_type: DPSW_COMPONENT_TYPE_C_VLAN\nflooding cfg: DPSW_FLOODING_PER_FDB\n\
             broadcast cfg: DPSW_BRODCAST_PER_FDB\n",
            dpsw_if_block(0, "dpmac.5", "down", 13),
            dpsw_if_block(1, "none", "n/a", 13),
        );
        let detail = assemble_dpsw_detail(&parse::parse_dpsw_info(&capture));
        assert_eq!(detail.flooding_cfg, Some(FloodingCfg::PerFdb));
        assert_eq!(detail.broadcast_cfg, Some(BroadcastCfg::PerFdb));
    }

    #[test]
    fn observe_dpsw_assembles_the_typed_detail() {
        // The 4.2 wiring: observe_dpsw drives `dpsw info` and assembles the typed detail (the
        // loud stub is gone); re-observation is the convergence oracle.
        let cap = v_dpsw_4_capture();
        let runner = ScriptedRunner::canned(&[("dpsw info dpsw.3", &cap)]);
        let mc = RestoolMc::with_runner(runner, DprcId::new(1));
        let detail = mc
            .observe_dpsw(DprcId::new(1), ObjectRef::new(Family::Dpsw, 3))
            .expect("typed assembly");
        assert_eq!(detail.num_ifs.map(NumIfs::get), Some(2));
        assert_eq!(
            detail.ifaces[&0].face,
            DpswIfFace::Connected(ObjectRef::new(Family::Dpmac, 5))
        );
        assert_eq!(mc.runner().calls()[0], vec!["dpsw", "info", "dpsw.3"]);
    }

    // ---- dpdmux info typed parse + assembly (dpdmux-typestate task 5.2; bead dpaa2-controlplane-17y.14) ----

    /// The V-DPDMUX-1 capture verbatim (`results/V-DPDMUX-1-rev2/step-2-probe-0.txt`, API
    /// 6.10): the gated lines are absent and interface 0 faces dpmac.4.
    const V_DPDMUX_1_PROBE: &str = "dpdmux version: 6.10\n\
        dpdmux id: 0\n\
        plugged state: unplugged\n\
        endpoints:\n\
        interface 0:\n\
        \tconnection: dpmac.4\n\
        \tlink state: down\n\
        \tmax frame length: 1536\n\
        \tingress_all_frames: 0\n\
        \tingress_all_bytes: 0\n\
        \tingress_filtered_frames: 0\n\
        \tingress_discarded_frames: 0\n\
        \tingress_multicast_frames: 0\n\
        \tingress_multicast_bytes: 0\n\
        \tingress_broadcast_frames: 0\n\
        \tingress_broadcast_bytes: 0\n\
        \tegress_all_frames: 0\n\
        \tegress_all_bytes: 0\n\
        \tegress_discarded_frames: 0\n\
        \tingress_nobuffer_discards: 0\n\
        interface 1:\n\
        \tconnection: none\n\
        \tlink state: n/a\n\
        \tmax frame length: 1536\n\
        \tingress_all_frames: 0\n\
        \tingress_all_bytes: 0\n\
        \tingress_filtered_frames: 0\n\
        \tingress_discarded_frames: 0\n\
        \tingress_multicast_frames: 0\n\
        \tingress_multicast_bytes: 0\n\
        \tingress_broadcast_frames: 0\n\
        \tingress_broadcast_bytes: 0\n\
        \tegress_all_frames: 0\n\
        \tegress_all_bytes: 0\n\
        \tegress_discarded_frames: 0\n\
        \tingress_nobuffer_discards: 0\n\
        dpdmux_attr.options value is: 0\n\
        DPDMUX address table method: DPDMUX_METHOD_C_VLAN_MAC\n\
        DPDMUX manipulation type: DPDMUX_MANIP_NONE\n\
        number of interfaces (excluding the uplink interface): 1\n\
        default interface: 0\n\
        frame storage memory size: 1024\n";

    /// The V-DPDMUX-2 capture (`results/V-DPDMUX-2-rev2/uplink-info0-mux.txt`): byte-identical
    /// to [`V_DPDMUX_1_PROBE`] but for interface 0's connection line.
    fn v_dpdmux_2_uplink() -> String {
        V_DPDMUX_1_PROBE.replace("connection: dpmac.4", "connection: dpni.1")
    }

    fn dpdmux_detail_of(text: &str) -> DpdmuxDetail {
        assemble_dpdmux_detail(&parse::parse_dpdmux_info(text))
    }

    #[test]
    fn dpdmux_detail_parses_the_v_dpdmux_1_capture() {
        let detail = dpdmux_detail_of(V_DPDMUX_1_PROBE);
        assert_eq!(detail.id, Some(0));
        assert_eq!(detail.plugged, Some(false));
        let opts = detail.options.as_ref().expect("options line present");
        assert!(opts.named().is_empty() && opts.escapes().is_empty());
        assert_eq!(detail.method, Some(Method::CVlanMac));
        assert_eq!(detail.manip.as_deref(), Some("DPDMUX_MANIP_NONE"));
        assert_eq!(detail.num_ifs, Some(1));
        assert_eq!(detail.default_if, Some(0));
        assert_eq!(detail.mem_size, Some(1024));
        // Scenario: a version-gated field is honest, not zero.
        assert_eq!(detail.max_dmat_entries, None);
        assert_eq!(detail.max_mc_groups, None);
        assert_eq!(detail.max_vlan_ids, None);
        assert_eq!(detail.custom_key_size, None);
        let if0 = &detail.ifaces[&0];
        assert_eq!(
            if0.face,
            DpswIfFace::Connected(ObjectRef::new(Family::Dpmac, 4))
        );
        assert_eq!(if0.link, Some(IfLinkState::Down));
        assert_eq!(if0.max_frame_length, Some(1536));
        let if1 = &detail.ifaces[&1];
        assert_eq!(if1.face, DpswIfFace::Disconnected);
        assert_eq!(if1.link, Some(IfLinkState::NotApplicable));
        // Both interfaces carry all 12 verbatim counters, each read back Known(0).
        for iface in [if0, if1] {
            let rows = iface.counters.rows();
            assert_eq!(
                rows.iter().map(|(n, _)| n.as_str()).collect::<Vec<_>>(),
                DPDMUX_COUNTERS.to_vec()
            );
            assert!(rows.iter().all(|(_, r)| *r == DpswCounterRead::Known(0)));
        }

        // The pinned-board honest-absence path end to end: the face judges converged.
        let intent = dpdmux::DpdmuxCfg {
            method: Method::CVlanMac,
            ..dpdmux::KERNEL_CFG
        };
        let DemuxFace::Observed(demux) = observed_demux_face(&detail) else {
            panic!("the capture is fully observable");
        };
        assert_eq!(
            demux.interfaces,
            BTreeMap::from([(0, ObjectRef::new(Family::Dpmac, 4))])
        );
        assert!(dpdmux::census_converged(&intent, &demux.sig));
    }

    #[test]
    fn dpdmux_detail_parses_the_v_dpdmux_2_uplink_capture() {
        let detail = dpdmux_detail_of(&v_dpdmux_2_uplink());
        assert_eq!(
            detail.ifaces[&0].face,
            DpswIfFace::Connected(ObjectRef::new(Family::Dpni, 1))
        );
        assert_eq!(detail.ifaces[&1].face, DpswIfFace::Disconnected);
    }

    #[test]
    fn dpdmux_truncated_counter_list_stays_honest() {
        // Cut interface 0 after its 6th counter: the read rows stay Known, the tail is Unread.
        let cut = V_DPDMUX_1_PROBE
            .find("\tingress_broadcast_frames")
            .expect("capture carries the row");
        let tail = V_DPDMUX_1_PROBE.find("interface 1:").expect("second block");
        let text = format!("{}{}", &V_DPDMUX_1_PROBE[..cut], &V_DPDMUX_1_PROBE[tail..]);
        let detail = dpdmux_detail_of(&text);
        let rows = detail.ifaces[&0].counters.rows();
        assert_eq!(rows.len(), 12);
        for (i, (_, read)) in rows.iter().enumerate() {
            let want = if i < 6 {
                DpswCounterRead::Known(0)
            } else {
                DpswCounterRead::Unread
            };
            assert_eq!(*read, want);
        }
        // Counters are display-only: the plan face still judges what it read.
        assert!(matches!(
            observed_demux_face(&detail),
            DemuxFace::Observed(_)
        ));
    }

    #[test]
    fn dpdmux_detail_parses_the_gated_lines_at_v4() {
        let text = V_DPDMUX_1_PROBE.replace("DPDMUX_METHOD_C_VLAN_MAC", "DPDMUX_METHOD_CUSTOM")
            + "max_dmat_entries: 64\nmax_mc_groups: 32\nmax_vlan_ids: 16\ncustom_key_size: 24\n";
        let detail = dpdmux_detail_of(&text);
        assert_eq!(detail.method, Some(Method::Custom));
        assert_eq!(detail.max_dmat_entries, Some(64));
        assert_eq!(detail.max_mc_groups, Some(32));
        assert_eq!(detail.max_vlan_ids, Some(16));
        assert_eq!(detail.custom_key_size, Some(24));
    }

    #[test]
    fn dpdmux_unknown_option_bit_rides_a_raw_escape() {
        // Scenario: a foreign undecodable demux does not kill the run.
        let text = V_DPDMUX_1_PROBE.replace(
            "options value is: 0\n",
            "options value is: 0x10\n\tUnrecognized options found...\n",
        );
        let detail = dpdmux_detail_of(&text);
        let opts = detail.options.as_ref().expect("options line present");
        assert!(opts.named().is_empty());
        assert_eq!(
            opts.escapes().iter().copied().collect::<Vec<_>>(),
            vec![DpdmuxRawEscape::new(0x10)]
        );
        // Options join no census judgment, so the face still judges what it read.
        assert!(matches!(
            observed_demux_face(&detail),
            DemuxFace::Observed(_)
        ));
    }

    #[test]
    fn dpdmux_named_option_bits_decode_beside_an_escape() {
        let opts = decode_dpdmux_options(0x62 | 0x10);
        assert_eq!(
            opts.named().iter().copied().collect::<Vec<_>>(),
            DpdmuxOpt::MC_VOCABULARY.to_vec()
        );
        assert_eq!(opts.escapes().len(), 1);
    }

    #[test]
    fn dpdmux_absent_options_line_is_unobservable_not_empty() {
        let text = V_DPDMUX_1_PROBE.replace("dpdmux_attr.options value is: 0\n", "");
        assert_eq!(dpdmux_detail_of(&text).options, None);
    }

    #[test]
    fn observe_dpdmux_assembles_the_typed_detail() {
        let runner = ScriptedRunner::canned(&[("dpdmux info dpdmux.0", V_DPDMUX_1_PROBE)]);
        let mc = RestoolMc::with_runner(runner, DprcId::new(1));
        let detail = mc
            .observe_dpdmux(DprcId::new(1), ObjectRef::new(Family::Dpdmux, 0))
            .expect("typed assembly");
        assert_eq!(detail.method, Some(Method::CVlanMac));
        assert_eq!(mc.runner().calls()[0], vec!["dpdmux", "info", "dpdmux.0"]);
    }

    // Each probe projects its half of the one `dpdmux info` spawn, and the halves put back
    // together are restool's own assembly (portal-carried-surface design D4).
    #[test]
    fn the_dpdmux_probes_recompose_the_typed_detail() {
        use dpaa2_api::contract::{Probe, Readback, WireRead};
        let runner = ScriptedRunner::canned(&[("dpdmux info dpdmux.0", V_DPDMUX_1_PROBE)]);
        let mc = RestoolMc::with_runner(runner, DprcId::new(1));
        let dpdmux = ObjectRef::new(Family::Dpdmux, 0);
        let whole = mc.observe_dpdmux(DprcId::new(1), dpdmux).expect("whole");
        let interfaces = whole.num_ifs.expect("num_ifs") + 1;
        let Ok(Readback::DpdmuxAttributes(mut detail)) =
            mc.read(&Probe::DpdmuxAttributes { dpdmux })
        else {
            panic!("attributes");
        };
        let facts = Probe::DprcFacts {
            object: dpdmux,
            interfaces,
        };
        let Ok(Readback::DprcFacts { plugged, ports }) = mc.read(&facts) else {
            panic!("facts");
        };
        let probe = Probe::DpdmuxPorts {
            dpdmux,
            interfaces,
            skip_uplink: false,
        };
        let Ok(Readback::DpdmuxPorts(readouts)) = mc.read(&probe) else {
            panic!("ports");
        };
        assert_eq!((detail.plugged, detail.ifaces.len()), (None, 0));
        detail.plugged = plugged;
        for (k, port) in ports {
            let readout = &readouts[&k];
            let iface = DpdmuxIfDetail {
                face: port.face,
                link: port.link,
                max_frame_length: readout.max_frame_length,
                counters: readout.counters.clone(),
            };
            detail.ifaces.insert(k, iface);
        }
        assert_eq!(detail, whole);
        let other = Probe::DprcFacts {
            object: ObjectRef::new(Family::Dpni, 0),
            interfaces: 1,
        };
        assert!(matches!(mc.read(&other), Err(Error::NotCarried { .. })));
    }

    // A switch's dprc facts project the faces and links of its one `dpsw info` spawn
    // (portal-carried-surface design D4).
    #[test]
    fn the_dpsw_facts_answer_its_interface_faces() {
        use dpaa2_api::contract::{PortFace, Probe, Readback, WireRead};
        let capture = v_dpsw_4_capture();
        let runner = ScriptedRunner::canned(&[("dpsw info dpsw.0", capture.as_str())]);
        let mc = RestoolMc::with_runner(runner, DprcId::new(1));
        let facts = Probe::DprcFacts {
            object: ObjectRef::new(Family::Dpsw, 0),
            interfaces: 2,
        };
        let Ok(Readback::DprcFacts { plugged, ports }) = mc.read(&facts) else {
            panic!("facts");
        };
        assert_eq!(plugged, None);
        let uplink = PortFace {
            face: DpswIfFace::Connected(ObjectRef::new(Family::Dpmac, 5)),
            link: Some(IfLinkState::Down),
        };
        let free = PortFace {
            face: DpswIfFace::Disconnected,
            link: Some(IfLinkState::NotApplicable),
        };
        assert_eq!(ports, BTreeMap::from([(0, uplink), (1, free)]));
    }

    // ---- DPMAC-I7: a deviating counter row set keeps its rows (dpmac.qnt readoutKeepsRows) ----

    /// The vocabulary rows rendered in `names` order, each valued at its position.
    fn rendered(names: &[&str]) -> Vec<(String, u64)> {
        names
            .iter()
            .zip(0u64..)
            .map(|(row, value)| ((*row).to_owned(), value))
            .collect()
    }

    /// The rows of a deviating readout; panics on a match.
    fn signal_rows(readout: CounterReadout) -> (usize, usize, Vec<CounterRow>) {
        let CounterReadout::VersionSignal {
            expected,
            got,
            rows,
        } = readout
        else {
            panic!("a deviating row set is a version signal: {readout:?}");
        };
        (expected, got, rows)
    }

    #[test]
    fn an_exact_counter_row_set_reads_the_vocabulary() {
        let readout = classify_dpmac_counters(&rendered(&DPMAC_COUNTERS_1039));
        let CounterReadout::Vocabulary(values) = readout else {
            panic!("an exact match reads the vocabulary: {readout:?}");
        };
        assert_eq!(values.len(), 28);
        assert_eq!(
            values[27],
            (DPMAC_COUNTERS_1039[27].to_owned(), CounterRead::Known(27))
        );
    }

    #[test]
    fn an_over_counter_row_set_keeps_every_row_marked_by_membership() {
        let mut names = DPMAC_COUNTERS_1039.to_vec();
        names.extend(["tx control", "tx fcs errors"]);
        let (expected, got, rows) = signal_rows(classify_dpmac_counters(&rendered(&names)));
        assert_eq!((expected, got, rows.len()), (28, 30, 30));
        assert_eq!(rows.iter().filter(|row| row.expected).count(), 28);
        assert_eq!(
            rows[29],
            CounterRow {
                counter: "tx fcs errors".to_owned(),
                value: CounterRead::Known(29),
                expected: false,
            }
        );
    }

    #[test]
    fn a_short_counter_row_set_reads_the_missing_row_not_read() {
        let (expected, got, rows) = signal_rows(classify_dpmac_counters(&rendered(
            &DPMAC_COUNTERS_1039[1..],
        )));
        assert_eq!((expected, got, rows.len()), (28, 27, 28));
        assert_eq!(rows[0].value, CounterRead::Known(0));
        assert_eq!(
            rows[27],
            CounterRow {
                counter: DPMAC_COUNTERS_1039[0].to_owned(),
                value: CounterRead::NotRead,
                expected: true,
            }
        );
    }

    #[test]
    fn a_reordered_counter_row_set_deviates_with_every_row_expected() {
        let mut names = DPMAC_COUNTERS_1039.to_vec();
        names.swap(0, 1);
        let (_, got, rows) = signal_rows(classify_dpmac_counters(&rendered(&names)));
        assert_eq!((got, rows.len()), (28, 28));
        assert!(rows.iter().all(|row| row.expected));
        assert_eq!(rows[0].counter, DPMAC_COUNTERS_1039[1]);
    }

    #[test]
    fn an_unknown_counter_name_is_kept_and_the_displaced_row_reads_not_read() {
        let mut names = DPMAC_COUNTERS_1039.to_vec();
        names[0] = "rx bogus";
        let (_, got, rows) = signal_rows(classify_dpmac_counters(&rendered(&names)));
        assert_eq!((got, rows.len()), (28, 29));
        assert_eq!(
            rows[0],
            CounterRow {
                counter: "rx bogus".to_owned(),
                value: CounterRead::Known(0),
                expected: false,
            }
        );
        assert_eq!(rows[28].counter, DPMAC_COUNTERS_1039[0]);
        assert_eq!(rows[28].value, CounterRead::NotRead);
    }
}
