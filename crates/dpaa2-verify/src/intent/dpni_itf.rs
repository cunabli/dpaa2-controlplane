//! Reader for frozen dpni create-surface ITF traces (`models/traces/families/dpni/*.itf.json`,
//! emitted by `models/families/dpni_scenario.qnt` module `dpni_scenario` via `pnpm model:freeze-dpni`).
//!
//! The stepped-machine twin of the dprc reader ([`crate::intent::dprc_itf`]): the `world` var
//! walks a directed create → read-back → primary-MAC scenario, and this reader reduces
//! each frozen state to a `DpniWorld` built from the real
//! [`dpaa2_api::families::dpni`] value types, so `tests/dpni_replay.rs` can drive the
//! dpni-typestate task-2.1/2.2 core through the same transitions and compare. The
//! transition between two states is not named in the ITF; the replayer infers it from
//! the state delta, mirroring `dpni_scenario`'s action set.
//!
//! Decoding a `Created(CreateCfg)` state builds the full `DpniCfg` through the crate's
//! refined range constructors: a frozen accepted-create field outside the board-verified
//! envelope has no Rust constructor, so it surfaces here as a parse error — a model↔core
//! divergence made loud, never papered over (dpni-typestate design D2). The write-only
//! `dist_key_size` (dpni-typestate design D4) is decoded into the create block but is
//! dropped from the observation the replay compares on.
//!
//! Mapping (the only place the two encodings are reconciled) — every sum tag is the Rust
//! variant name verbatim (the ADR-0014 lint-bijection makes them identical spellings), with
//! one exception: the `DeadOptionRefusal` tag maps to `DpniRefusal::DeadOption`:
//! - `DpniState` (`Absent`/`Created`), `Outcome`/`Refusal`, `DpniOpt`, `RawEscape`,
//!   `Unrepresentable` ⇒ the [`dpaa2_api::families::dpni`] types of the same name;
//! - the `CreateCfg` numeric fields ⇒ the refined range newtypes;
//! - `primaryMac` (a six-element `List[int]`) ⇒ `MacAddr`'s octets.
//!
//! `Attempt` ⇒ the enum of the same name: the input a refused create was judged on, so the
//! replay re-derives the refusal (bead dpaa2-controlplane-t799.8.7). A recorded raw cfg is
//! decoded into a `RawCfg` of bare counts, and `RawCfg::refine` is the one path that builds a
//! `DpniCfg` through the range constructors, for a created block and a refused one alike.
//!
//! The rebuild-refusal machine (`dpni_rebuild.qnt`, its `World` with `createdThisRun`,
//! `observed`, and `disposition`) has no frozen trace, so nothing replays it; its law runs
//! only under `quint test` (bead dpaa2-controlplane-dla.3).

use serde_json::Value;

use dpaa2_api::core::model::MacAddr;
use dpaa2_api::families::dpni::{
    DistKeySize, DpniCfg, DpniOpt, FsEntries, InterfaceConstruct, MacFilterEntries, NumCeetmCh,
    NumCgs, NumOpr, NumQueues, NumTcs, OptionMask, QosEntries, RawEscape, Unrepresentable,
    VlanFilterEntries,
};
use dpaa2_api::intent::Dataplane;

use crate::itf::{field, num, set_items, tag};

/// The dpni create state (`dpni_lifecycle.qnt` `type DpniState`), carrying the full decoded create
/// block for a created dpni.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum DpniPhase {
    /// No dpni — the `Absent` state (a refused create leaves this).
    Absent,
    /// A created dpni and its immutable create block (`Created(CreateCfg)`).
    Created(DpniCfg),
}

/// A create refusal (`dpni_lifecycle` `type Refusal`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum DpniRefusal {
    /// A cfg field outside the restool envelope.
    RangeViolation,
    /// A dead option / `num_rx_tcs` requested, named.
    DeadOption(Unrepresentable),
    /// `UserspaceEvent` has no dpni profile (ADR-0012).
    UnpricedDataplane,
}

/// The recorded outcome of the transition that produced a state (`dpni_lifecycle`
/// `type Outcome`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum DpniOutcome {
    /// The step was accepted.
    Accepted,
    /// The step was refused.
    Refused(DpniRefusal),
}

/// A create block as recorded (`dpni.qnt` `type CreateCfg`): each range field a bare count
/// the range constructors have not judged yet.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct RawCfg {
    /// The options mask (named flags and escapes only).
    pub options: OptionMask,
    /// `numQueues`.
    pub num_queues: u16,
    /// `numTcs`.
    pub num_tcs: u16,
    /// `macFilterEntries`.
    pub mac_filter_entries: u16,
    /// `vlanFilterEntries`.
    pub vlan_filter_entries: u16,
    /// `qosEntries`.
    pub qos_entries: u16,
    /// `fsEntries`.
    pub fs_entries: u16,
    /// `numCgs`.
    pub num_cgs: u16,
    /// `distKeySize`.
    pub dist_key_size: u16,
    /// `numCeetmCh`.
    pub num_ceetm_ch: u16,
    /// `numOpr`.
    pub num_opr: u16,
    /// `rootContainer`.
    pub root_container: bool,
}

impl RawCfg {
    /// Builds the full refined [`DpniCfg`] through each field's range constructor.
    ///
    /// # Errors
    ///
    /// Names the first field outside the board-verified create envelope.
    pub fn refine(&self) -> Result<DpniCfg, String> {
        Ok(DpniCfg {
            options: self.options.clone(),
            num_queues: ranged("numQueues", self.num_queues, NumQueues::new)?,
            num_tcs: ranged("numTcs", self.num_tcs, NumTcs::new)?,
            mac_filter_entries: ranged(
                "macFilterEntries",
                self.mac_filter_entries,
                MacFilterEntries::new,
            )?,
            vlan_filter_entries: ranged(
                "vlanFilterEntries",
                self.vlan_filter_entries,
                VlanFilterEntries::new,
            )?,
            qos_entries: ranged("qosEntries", self.qos_entries, QosEntries::new)?,
            fs_entries: ranged("fsEntries", self.fs_entries, FsEntries::new)?,
            num_cgs: ranged("numCgs", self.num_cgs, NumCgs::new)?,
            dist_key_size: ranged("distKeySize", self.dist_key_size, DistKeySize::new)?,
            num_ceetm_ch: ranged("numCeetmCh", self.num_ceetm_ch, NumCeetmCh::new)?,
            num_opr: ranged("numOpr", self.num_opr, NumOpr::new)?,
            root_container: self.root_container,
        })
    }
}

/// What the recorded outcome was judged on (`dpni_scenario.qnt` `type Attempt`).
// The variant names mirror the model's tags, so they share its `Attempt` suffix.
#[allow(clippy::enum_variant_names)]
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Attempt {
    /// Beside init and every accepted step (`NoAttempt`).
    NoAttempt,
    /// Beside an unpriced managed create: its dataplane and construct (`CreateDerivedAttempt`).
    CreateDerivedAttempt {
        /// The requested dataplane.
        dataplane: Dataplane,
        /// The requested interface construct.
        interface: InterfaceConstruct,
    },
    /// Beside an out-of-envelope bare create: the cfg refused (`CreateRawAttempt`).
    CreateRawAttempt(RawCfg),
    /// Beside a dead-option create: the item refused (`CreateUnrepresentableAttempt`).
    CreateUnrepresentableAttempt(Unrepresentable),
}

/// One frozen `world` state (`dpni_scenario` `type World`): the create state, the runtime
/// primary MAC, the recorded outcome, and what that outcome was judged on.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct DpniWorld {
    /// The dpni create state (with the full create block for a created dpni).
    pub dpni: DpniPhase,
    /// The runtime primary MAC (`MacAddr::ZERO` when unset).
    pub primary_mac: MacAddr,
    /// The recorded outcome of the transition that produced this state.
    pub last_outcome: DpniOutcome,
    /// What the recorded outcome was judged on (`world.lastAttempt`).
    pub last_attempt: Attempt,
}

/// One named MC flag (`dpni.qnt` `type DpniOpt`).
fn dpni_opt(v: &Value) -> Result<DpniOpt, String> {
    Ok(match tag(v)? {
        "SingleSender" => DpniOpt::SingleSender,
        "CustomCg" => DpniOpt::CustomCg,
        "HasKeyMasking" => DpniOpt::HasKeyMasking,
        "HasOpr" => DpniOpt::HasOpr,
        "OprPerTc" => DpniOpt::OprPerTc,
        "TxFrmRelease" => DpniOpt::TxFrmRelease,
        "HasPolicing" => DpniOpt::HasPolicing,
        "SharedCongestion" => DpniOpt::SharedCongestion,
        "NoMacFilter" => DpniOpt::NoMacFilter,
        "StashingDis" => DpniOpt::StashingDis,
        other => return Err(format!("unknown DpniOpt tag `{other}`")),
    })
}

/// One provenance-carrying raw escape (`dpni.qnt` `type RawEscape`).
fn raw_escape(v: &Value) -> Result<RawEscape, String> {
    match tag(v)? {
        "PfdrInPeb" => Ok(RawEscape::PfdrInPeb),
        "HasReplication" => Ok(RawEscape::HasReplication),
        other => Err(format!("unknown RawEscape tag `{other}`")),
    }
}

/// The option mask (`dpni.qnt` `type OptionMask`), built through the additive builder so
/// no unnamed flag or arbitrary bit can enter.
fn option_mask(v: &Value) -> Result<OptionMask, String> {
    let mut mask = OptionMask::empty();
    for f in set_items(field(v, "flags")?)? {
        mask = mask.with_flag(dpni_opt(f)?);
    }
    for e in set_items(field(v, "escapes")?)? {
        mask = mask.with_escape(raw_escape(e)?);
    }
    Ok(mask)
}

/// A refined range field: the count `v` of JSON key `key`, fed to the newtype constructor
/// `ctor`. A frozen value outside the board-verified envelope fails the constructor — a
/// loud model↔core divergence.
fn ranged<T>(
    key: &str,
    v: u16,
    ctor: impl Fn(u16) -> Result<T, dpaa2_api::core::error::Error>,
) -> Result<T, String> {
    ctor(v).map_err(|e| format!("{key}: {e}"))
}

/// The `#bigint` at JSON key `key` as a bare count.
fn count(cfg: &Value, key: &str) -> Result<u16, String> {
    let raw = num(field(cfg, key)?)?;
    u16::try_from(raw).map_err(|_| format!("{key} {raw} exceeds u16"))
}

/// The create block (`dpni.qnt` `type CreateCfg`) as a [`RawCfg`], not yet judged.
fn raw_cfg(v: &Value) -> Result<RawCfg, String> {
    Ok(RawCfg {
        options: option_mask(field(v, "options")?)?,
        num_queues: count(v, "numQueues")?,
        num_tcs: count(v, "numTcs")?,
        mac_filter_entries: count(v, "macFilterEntries")?,
        vlan_filter_entries: count(v, "vlanFilterEntries")?,
        qos_entries: count(v, "qosEntries")?,
        fs_entries: count(v, "fsEntries")?,
        num_cgs: count(v, "numCgs")?,
        dist_key_size: count(v, "distKeySize")?,
        num_ceetm_ch: count(v, "numCeetmCh")?,
        num_opr: count(v, "numOpr")?,
        root_container: field(v, "rootContainer")?
            .as_bool()
            .ok_or("rootContainer is not a bool")?,
    })
}

/// The create block (`dpni.qnt` `type CreateCfg`) as the full refined [`DpniCfg`].
fn create_cfg(v: &Value) -> Result<DpniCfg, String> {
    raw_cfg(v)?.refine()
}

/// The dpni create state (`dpni_lifecycle.qnt` `type DpniState`).
fn dpni_phase(v: &Value) -> Result<DpniPhase, String> {
    Ok(match tag(v)? {
        "Absent" => DpniPhase::Absent,
        "Created" => DpniPhase::Created(create_cfg(&v["value"])?),
        other => return Err(format!("unknown DpniState tag `{other}`")),
    })
}

/// An `Unrepresentable` sum value (`dpni_lifecycle` `type Unrepresentable`).
fn unrepresentable(v: &Value) -> Result<Unrepresentable, String> {
    Ok(match tag(v)? {
        "MacAddrCreate" => Unrepresentable::MacAddrCreate,
        "MaxSenders" => Unrepresentable::MaxSenders,
        "MaxTcs" => Unrepresentable::MaxTcs,
        "MaxDistPerTc" => Unrepresentable::MaxDistPerTc,
        "MaxFsEntriesPerTc" => Unrepresentable::MaxFsEntriesPerTc,
        "MaxUnicastFilters" => Unrepresentable::MaxUnicastFilters,
        "MaxMulticastFilters" => Unrepresentable::MaxMulticastFilters,
        "MaxVlanFilters" => Unrepresentable::MaxVlanFilters,
        "MaxQosEntries" => Unrepresentable::MaxQosEntries,
        "MaxQosKeySize" => Unrepresentable::MaxQosKeySize,
        "MaxDistKeySize" => Unrepresentable::MaxDistKeySize,
        "NumRxTcs" => Unrepresentable::NumRxTcs,
        other => return Err(format!("unknown Unrepresentable tag `{other}`")),
    })
}

/// A `Refusal` sum value (`dpni_lifecycle` `type Refusal`).
fn refusal(v: &Value) -> Result<DpniRefusal, String> {
    Ok(match tag(v)? {
        "RangeViolation" => DpniRefusal::RangeViolation,
        "DeadOptionRefusal" => DpniRefusal::DeadOption(unrepresentable(&v["value"])?),
        "UnpricedDataplane" => DpniRefusal::UnpricedDataplane,
        other => return Err(format!("unknown Refusal tag `{other}`")),
    })
}

/// An `Outcome` sum value (`dpni_lifecycle` `type Outcome`).
fn outcome(v: &Value) -> Result<DpniOutcome, String> {
    Ok(match tag(v)? {
        "Accepted" => DpniOutcome::Accepted,
        "Refused" => DpniOutcome::Refused(refusal(&v["value"])?),
        other => return Err(format!("unknown Outcome tag `{other}`")),
    })
}

/// A `Dataplane` sum value (`types.qnt` `type Dataplane`).
fn dataplane(v: &Value) -> Result<Dataplane, String> {
    Ok(match tag(v)? {
        "KernelNetlink" => Dataplane::KernelNetlink,
        "UserspacePoll" => Dataplane::UserspacePoll,
        "UserspaceEvent" => Dataplane::UserspaceEvent,
        other => return Err(format!("unknown Dataplane tag `{other}`")),
    })
}

/// An `InterfaceConstruct` sum value (`dpni.qnt` `type InterfaceConstruct`).
fn interface_construct(v: &Value) -> Result<InterfaceConstruct, String> {
    Ok(match tag(v)? {
        "PhysicalPort" => InterfaceConstruct::PhysicalPort,
        "InjectionPair" => InterfaceConstruct::InjectionPair,
        "Loopback" => InterfaceConstruct::Loopback,
        "FabricPort" => InterfaceConstruct::FabricPort,
        other => return Err(format!("unknown InterfaceConstruct tag `{other}`")),
    })
}

/// The `CreateDerivedAttempt` payload: the requested dataplane and interface construct.
fn derived_attempt(request: &Value) -> Result<Attempt, String> {
    Ok(Attempt::CreateDerivedAttempt {
        dataplane: dataplane(field(request, "dataplane")?)?,
        interface: interface_construct(field(request, "interface")?)?,
    })
}

/// An `Attempt` sum value (`dpni_scenario` `type Attempt`).
fn attempt(v: &Value) -> Result<Attempt, String> {
    Ok(match tag(v)? {
        "NoAttempt" => Attempt::NoAttempt,
        "CreateDerivedAttempt" => derived_attempt(field(v, "value")?)
            .map_err(|e| format!("CreateDerivedAttempt payload: {e}"))?,
        "CreateRawAttempt" => Attempt::CreateRawAttempt(
            raw_cfg(field(v, "value")?).map_err(|e| format!("CreateRawAttempt payload: {e}"))?,
        ),
        "CreateUnrepresentableAttempt" => Attempt::CreateUnrepresentableAttempt(
            unrepresentable(field(v, "value")?)
                .map_err(|e| format!("CreateUnrepresentableAttempt payload: {e}"))?,
        ),
        other => return Err(format!("unknown Attempt tag `{other}`")),
    })
}

/// The six-octet primary MAC (`dpni_scenario` `type MacBytes = List[int]`).
fn primary_mac(v: &Value) -> Result<MacAddr, String> {
    let items = v.as_array().ok_or("primaryMac is not a list")?;
    let octets: Vec<u8> = items
        .iter()
        .map(|b| {
            let n = num(b)?;
            u8::try_from(n).map_err(|_| format!("mac octet {n} exceeds a byte"))
        })
        .collect::<Result<_, String>>()?;
    let arr: [u8; 6] = octets
        .try_into()
        .map_err(|o: Vec<u8>| format!("primaryMac has {} octets, not 6", o.len()))?;
    Ok(MacAddr::new(arr))
}

/// One frozen `world` state as a [`DpniWorld`].
fn world_view(w: &Value) -> Result<DpniWorld, String> {
    Ok(DpniWorld {
        dpni: dpni_phase(field(w, "dpni")?)?,
        primary_mac: primary_mac(field(w, "primaryMac")?)?,
        last_outcome: outcome(field(w, "lastOutcome")?)?,
        last_attempt: attempt(field(w, "lastAttempt")?)?,
    })
}

/// Parses a frozen dpni-scenario trace into its per-state [`DpniWorld`]s.
///
/// # Errors
///
/// Returns a description of the first structural mismatch or a create block whose frozen
/// field falls outside the board-verified envelope (a model↔core divergence).
pub fn parse_dpni_trace(json: &str) -> Result<Vec<DpniWorld>, String> {
    let root: Value = serde_json::from_str(json).map_err(|e| e.to_string())?;
    field(&root, "states")?
        .as_array()
        .ok_or("trace has no states")?
        .iter()
        .map(|state| world_view(field(state, "world")?))
        .collect()
}
