//! Reader for frozen dpdmux-lifecycle ITF traces (`models/traces/families/dpdmux/*.itf.json`,
//! emitted by `models/families/dpdmux_lifecycle.qnt` module `dpdmux_lifecycle` via `pnpm model:freeze-dpdmux`).
//!
//! The create-configure twin of the dpsw reader ([`crate::intent::dpsw_itf`]): the `world` var
//! walks a directed create/destroy/read-back/bind run, and this reader reduces each frozen state
//! to a `DpdmuxWorld` over the dpdmux vocabulary, so `tests/dpdmux_replay.rs` can drive the real
//! [`dpaa2_api::families::dpdmux`] and [`dpaa2_api::plan::dpdmux`] judgments through the same
//! states and compare (dpdmux-typestate task 8.1).
//!
//! The create block decodes straight into the plain `DpdmuxCfg` record: it carries no
//! constructor judgment, so decoding pre-judges nothing. The replay runs the matrix, drift, and
//! census judgments over it. A frozen table size beyond its 16-bit create field is a decode
//! error, a model↔core divergence made loud.
//!
//! Mapping (the only place the two encodings are reconciled): `Method` (`Method…`),
//! `SteeringOwner`, and `ObservableSig` ⇒ the [`dpaa2_api::families::dpdmux`] types of the same
//! name. The model's third owner, `Restool`, has no Rust spelling (DPDMUX-I2), so a demux or a
//! steering step naming it is a decode error. The model `Refusal` has four faces and the Rust
//! family `Refusal` one: the three create faces the Rust create block makes unrepresentable
//! ride as `ModelRefusal` cases, and `ImmutableDrift` wraps the Rust variant. The `Outcome` sum
//! ⇒ `Option<ModelRefusal>`. The stored skip mask is not decoded: under the conservative facet
//! no judgment reads it (DPDMUX-I3; dpdmux-typestate design D8).
//!
//! `Attempt` ⇒ the enum of the same name: what the recorded outcome was judged on, a refused
//! create's `CreateRequest` or a drift judgment's intent (bead dpaa2-controlplane-t799.8.4). A
//! request may name the `Restool` owner, so a request owner decodes to `None` there instead of
//! failing.
//!
//! The edge refusals live on the core machine, not in `dpdmux_lifecycle`: `parse_core_trace`
//! reads the dpdmux edge runs of `models/families/dpdmux_scenario.qnt` module `dpdmux_scenario`
//! (`models/traces/families/dpdmux/edges/`) down to the objects present (with container and
//! plugged flag) and the edges standing, a `.fail()` step decoding to `None`. Each valued state
//! also carries `lastAttempt`, the connect a run announces before its refused step and the
//! blockers it claims, so the refused operands are read from the trace
//! (bead dpaa2-controlplane-t799.8.8). [`crate::itf`] lists the `CoreState` part this reads.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::Value;

use dpaa2_api::core::family::Family;
use dpaa2_api::families::dpdmux::{DpdmuxCfg, Method, ObservableSig, Refusal, SteeringOwner};

use crate::intent::link_itf::{ConnectBlocker, connect_blocker};
use crate::itf::{field, num, obj_ref, opt_obj_ref, set_items, state_var, tag, value_less};

/// Where the demux or its companion dpmcp lands (`dpdmux_lifecycle.qnt` `Scope`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Scope {
    /// The root container (`RootScope`).
    Root,
    /// A child container (`ChildScope`).
    Child,
}

/// The demux phase (`dpdmux_lifecycle.qnt` `DemuxPhase`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum DemuxPhase {
    /// Created, not bound (`PhaseCreated`).
    Created,
    /// Bound by kernel evb (`PhaseBound`).
    Bound,
}

/// The rule-table state the model can claim (`dpdmux_lifecycle.qnt` `RuleState`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum RuleState {
    /// The fresh object's table (`RulesAtCreate`).
    AtCreate,
    /// The typed unknown a bind leaves (`RulesHonestUnknown`; DPDMUX-I3).
    HonestUnknown,
}

/// One created demux (`dpdmux_lifecycle.qnt` `DemuxData`), the skip mask left out.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct DemuxView {
    /// The steering owner (`owner`).
    pub owner: SteeringOwner,
    /// The demux's container (`scope`).
    pub scope: Scope,
    /// The companion dpmcp's container (`companion`).
    pub companion: Scope,
    /// The create block, immutable after create (`cfg`; DPDMUX-I4).
    pub cfg: DpdmuxCfg,
    /// The live `default_if`, the sole mutable field (`defaultIf`).
    pub default_if: u32,
    /// The claimable rule state (`rules`).
    pub rules: RuleState,
    /// The phase (`phase`).
    pub phase: DemuxPhase,
}

/// The demux state (`dpdmux_lifecycle.qnt` `DemuxState`).
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum DemuxState {
    /// No demux (`Absent`).
    Absent,
    /// A created demux (`Demux(DemuxData)`).
    Demux(DemuxView),
}

/// What the model believes about the object (`dpdmux_lifecycle.qnt` `Belief`; DPDMUX-I7).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Belief {
    /// No read-back since the last mutation (`BeliefUnknown`).
    Unknown,
    /// A read-back found no demux (`BelievedAbsent`).
    Absent,
    /// A read-back found this signature (`BelievedPresent`).
    Present(ObservableSig),
}

/// A model refusal face (`dpdmux_lifecycle.qnt` `Refusal`).
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum ModelRefusal {
    /// `custom_key_size` sent below create V5 (`CustomKeySizeGate`; DPDMUX-I6).
    CustomKeySizeGate,
    /// The companion dpmcp outside the demux's container (`CompanionMisplaced`; DPDMUX-I6).
    CompanionMisplaced,
    /// The owner cannot operate the method (`InoperableMethod`; DPDMUX-I1).
    InoperableMethod,
    /// The Rust family refusal (`ImmutableDrift`; DPDMUX-I4).
    Family(Refusal),
}

/// A create request (`dpdmux_lifecycle.qnt` `CreateRequest`); `owner: None` is the model's
/// `Restool`, which has no Rust owner.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct CreateRequest {
    /// The steering owner (`owner`).
    pub owner: Option<SteeringOwner>,
    /// The demux's container (`scope`).
    pub scope: Scope,
    /// The companion dpmcp's container (`companion`).
    pub companion: Scope,
    /// The create block (`cfg`).
    pub cfg: DpdmuxCfg,
}

/// What the recorded outcome was judged on (`dpdmux_lifecycle.qnt` `Attempt`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Attempt {
    /// Beside init, an accepted create, and a destroy (`NoAttempt`).
    NoAttempt,
    /// Beside a refused create: the request refused (`CreateAttempt`).
    CreateAttempt(CreateRequest),
    /// Beside a drift judgment, accepted or refused: the intent judged (`DriftJudgment`).
    DriftJudgment(DpdmuxCfg),
}

/// Who executed a step (`dpdmux_lifecycle.qnt` `Executor`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Executor {
    /// The init pseudo-step (`ExecNone`).
    None,
    /// restool (`ExecRestool`).
    Restool,
    /// A steering owner (`ExecSteering`).
    Steering(SteeringOwner),
}

/// The step kind (`dpdmux_lifecycle.qnt` `StepKind`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum StepKind {
    /// `KInit`.
    Init,
    /// `KCreate`.
    Create,
    /// `KDestroy`.
    Destroy,
    /// `KObserve`.
    Observe,
    /// `KBind`.
    Bind,
    /// `KSetDefaultIf`.
    SetDefaultIf,
    /// `KWriteSkipMask`.
    WriteSkipMask,
}

/// One frozen `world` state (`dpdmux_lifecycle` `type World`).
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct DpdmuxWorld {
    /// The demux state.
    pub demux: DemuxState,
    /// The read-back belief.
    pub belief: Belief,
    /// Whether the last exit status was 0 (`lastExit == ExitOk`).
    pub last_exit_ok: bool,
    /// The recorded outcome: `None` is `Accepted`.
    pub last_outcome: Option<ModelRefusal>,
    /// What the recorded outcome was judged on.
    pub last_attempt: Attempt,
    /// Who executed the last step.
    pub executor: Executor,
    /// The last step's kind.
    pub kind: StepKind,
}

fn method(v: &Value) -> Result<Method, String> {
    Ok(match tag(v)? {
        "MethodNone" => Method::None,
        "MethodMac" => Method::Mac,
        "MethodCVlan" => Method::CVlan,
        "MethodCVlanMac" => Method::CVlanMac,
        "MethodCustom" => Method::Custom,
        other => return Err(format!("unknown Method tag `{other}`")),
    })
}

fn owner(v: &Value) -> Result<SteeringOwner, String> {
    Ok(match tag(v)? {
        "KernelEvb" => SteeringOwner::KernelEvb,
        "DpdkFlow" => SteeringOwner::DpdkFlow,
        "Restool" => return Err("restool steers nothing and has no Rust owner (DPDMUX-I2)".into()),
        other => return Err(format!("unknown SteeringOwner tag `{other}`")),
    })
}

fn scope(v: &Value) -> Result<Scope, String> {
    Ok(match tag(v)? {
        "RootScope" => Scope::Root,
        "ChildScope" => Scope::Child,
        other => return Err(format!("unknown Scope tag `{other}`")),
    })
}

/// A 16-bit table-size field; a frozen value beyond the create width is never truncated.
fn table_size(v: &Value, key: &str) -> Result<u16, String> {
    let n = num(field(v, key)?)?;
    u16::try_from(n).map_err(|_| format!("dpdmux {key} {n} exceeds the 16-bit create field"))
}

fn cfg(v: &Value) -> Result<DpdmuxCfg, String> {
    Ok(DpdmuxCfg {
        method: method(field(v, "method")?)?,
        num_ifs: num(field(v, "numIfs")?)?,
        default_if: num(field(v, "defaultIf")?)?,
        max_dmat_entries: table_size(v, "maxDmatEntries")?,
        max_mc_groups: table_size(v, "maxMcGroups")?,
        sends_custom_key_size: field(v, "sendsCustomKeySize")?
            .as_bool()
            .ok_or("sendsCustomKeySize is not a bool")?,
    })
}

fn sig(v: &Value) -> Result<ObservableSig, String> {
    Ok(ObservableSig {
        method: method(field(v, "method")?)?,
        num_ifs: num(field(v, "numIfs")?)?,
        max_dmat_entries: table_size(v, "maxDmatEntries")?,
        max_mc_groups: table_size(v, "maxMcGroups")?,
    })
}

fn demux(v: &Value) -> Result<DemuxState, String> {
    Ok(match tag(v)? {
        "Absent" => DemuxState::Absent,
        "Demux" => {
            let d = &v["value"];
            DemuxState::Demux(DemuxView {
                owner: owner(field(d, "owner")?)?,
                scope: scope(field(d, "scope")?)?,
                companion: scope(field(d, "companion")?)?,
                cfg: cfg(field(d, "cfg")?)?,
                default_if: num(field(d, "defaultIf")?)?,
                rules: match tag(field(d, "rules")?)? {
                    "RulesAtCreate" => RuleState::AtCreate,
                    "RulesHonestUnknown" => RuleState::HonestUnknown,
                    other => return Err(format!("unknown RuleState tag `{other}`")),
                },
                phase: match tag(field(d, "phase")?)? {
                    "PhaseCreated" => DemuxPhase::Created,
                    "PhaseBound" => DemuxPhase::Bound,
                    other => return Err(format!("unknown DemuxPhase tag `{other}`")),
                },
            })
        }
        other => return Err(format!("unknown DemuxState tag `{other}`")),
    })
}

fn belief(v: &Value) -> Result<Belief, String> {
    Ok(match tag(v)? {
        "BeliefUnknown" => Belief::Unknown,
        "BelievedAbsent" => Belief::Absent,
        "BelievedPresent" => Belief::Present(sig(&v["value"])?),
        other => return Err(format!("unknown Belief tag `{other}`")),
    })
}

fn outcome(v: &Value) -> Result<Option<ModelRefusal>, String> {
    Ok(match tag(v)? {
        "Accepted" => None,
        "Refused" => Some(match tag(&v["value"])? {
            "CustomKeySizeGate" => ModelRefusal::CustomKeySizeGate,
            "CompanionMisplaced" => ModelRefusal::CompanionMisplaced,
            "InoperableMethod" => ModelRefusal::InoperableMethod,
            "ImmutableDrift" => ModelRefusal::Family(Refusal::ImmutableDrift),
            other => return Err(format!("unknown Refusal tag `{other}`")),
        }),
        other => return Err(format!("unknown Outcome tag `{other}`")),
    })
}

/// A request owner: the model's `Restool` is `None`.
fn request_owner(v: &Value) -> Result<Option<SteeringOwner>, String> {
    if tag(v)? == "Restool" {
        Ok(None)
    } else {
        owner(v).map(Some)
    }
}

fn request(v: &Value) -> Result<CreateRequest, String> {
    Ok(CreateRequest {
        owner: request_owner(field(v, "owner")?)?,
        scope: scope(field(v, "scope")?)?,
        companion: scope(field(v, "companion")?)?,
        cfg: cfg(field(v, "cfg")?)?,
    })
}

fn attempt(v: &Value) -> Result<Attempt, String> {
    Ok(match tag(v)? {
        "NoAttempt" => Attempt::NoAttempt,
        "CreateAttempt" => Attempt::CreateAttempt(
            request(field(v, "value")?).map_err(|e| format!("CreateAttempt payload: {e}"))?,
        ),
        "DriftJudgment" => Attempt::DriftJudgment(
            cfg(field(v, "value")?).map_err(|e| format!("DriftJudgment payload: {e}"))?,
        ),
        other => return Err(format!("unknown Attempt tag `{other}`")),
    })
}

fn executor(v: &Value) -> Result<Executor, String> {
    Ok(match tag(v)? {
        "ExecNone" => Executor::None,
        "ExecRestool" => Executor::Restool,
        "ExecSteering" => Executor::Steering(owner(&v["value"])?),
        other => return Err(format!("unknown Executor tag `{other}`")),
    })
}

fn kind(v: &Value) -> Result<StepKind, String> {
    Ok(match tag(v)? {
        "KInit" => StepKind::Init,
        "KCreate" => StepKind::Create,
        "KDestroy" => StepKind::Destroy,
        "KObserve" => StepKind::Observe,
        "KBind" => StepKind::Bind,
        "KSetDefaultIf" => StepKind::SetDefaultIf,
        "KWriteSkipMask" => StepKind::WriteSkipMask,
        other => return Err(format!("unknown StepKind tag `{other}`")),
    })
}

fn world_view(w: &Value) -> Result<DpdmuxWorld, String> {
    let step = field(w, "lastStep")?;
    Ok(DpdmuxWorld {
        demux: demux(field(w, "demux")?)?,
        belief: belief(field(w, "belief")?)?,
        last_exit_ok: match tag(field(w, "lastExit")?)? {
            "ExitOk" => true,
            "ExitErr" => false,
            other => return Err(format!("unknown Exit tag `{other}`")),
        },
        last_outcome: outcome(field(w, "lastOutcome")?)?,
        last_attempt: attempt(field(w, "lastAttempt")?)?,
        executor: executor(field(step, "executor")?)?,
        kind: kind(field(step, "kind")?)?,
    })
}

/// Parses a frozen dpdmux-lifecycle trace into its per-state [`DpdmuxWorld`]s.
///
/// # Errors
///
/// Returns a description of the first structural mismatch or an unknown sum tag — a trace not
/// produced by `dpdmux_lifecycle` over the dpdmux vocabulary (a model↔core divergence).
pub fn parse_dpdmux_trace(json: &str) -> Result<Vec<DpdmuxWorld>, String> {
    let root: Value = serde_json::from_str(json).map_err(|e| e.to_string())?;
    field(&root, "states")?
        .as_array()
        .ok_or("trace has no states")?
        .iter()
        .map(|state| world_view(field(state, "world")?))
        .collect()
}

/// One core-machine endpoint (`core/types.qnt` `Endpoint`): family, object number, port.
pub type CoreEnd = (Family, u32, u32);

/// One core-machine object (`core/types.qnt` `ObjState`): its container (`parent`) and its
/// `plugged` flag.
pub type CoreObj = (Option<(Family, u32)>, bool);

/// The dpdmux-edge slice of one frozen `CoreState`: the objects present and the edges standing.
/// The core machine carries no create block and no label for an object.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct CoreSlice {
    /// The objects present (`s.objs`).
    pub objs: BTreeMap<(Family, u32), CoreObj>,
    /// The standing edges (`s.conns`).
    pub conns: Vec<(CoreEnd, CoreEnd)>,
}

fn core_end(v: &Value) -> Result<CoreEnd, String> {
    let (fam, n) = obj_ref(field(v, "obj")?)?;
    Ok((fam, n, num(field(v, "port")?)?))
}

/// The connect an edge run announces (`dpdmux_scenario.qnt` `Attempt`).
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum CoreAttempt {
    /// No connect announced (`NoAttempt`).
    NoAttempt,
    /// The connect the next, refused step attempts and why (`ConnectAttempt`).
    ConnectAttempt {
        /// The left end.
        left: CoreEnd,
        /// The right end.
        right: CoreEnd,
        /// The claimed blockers.
        because: BTreeSet<ConnectBlocker>,
    },
}

fn core_attempt(v: &Value) -> Result<CoreAttempt, String> {
    Ok(match tag(v)? {
        "NoAttempt" => CoreAttempt::NoAttempt,
        "ConnectAttempt" => {
            let ends = field(v, "value")?;
            CoreAttempt::ConnectAttempt {
                left: core_end(field(ends, "left")?)?,
                right: core_end(field(ends, "right")?)?,
                because: set_items(field(ends, "because")?)?
                    .iter()
                    .map(connect_blocker)
                    .collect::<Result<_, _>>()?,
            }
        }
        other => return Err(format!("unknown Attempt tag `{other}`")),
    })
}

fn core_slice(state: &Value) -> Result<Option<(CoreSlice, CoreAttempt)>, String> {
    if value_less(state) {
        return Ok(None);
    }
    let attempt = core_attempt(state_var(state, "lastAttempt")?)?;
    let s = state_var(state, "s")?;
    let mut objs = BTreeMap::new();
    for entry in field(s, "objs")?["#map"]
        .as_array()
        .ok_or("objs is not a map")?
    {
        let plugged = field(&entry[1], "plugged")?
            .as_bool()
            .ok_or("plugged is not a bool")?;
        objs.insert(
            obj_ref(&entry[0])?,
            (opt_obj_ref(field(&entry[1], "parent")?)?, plugged),
        );
    }
    let mut conns = Vec::new();
    for conn in set_items(field(s, "conns")?)? {
        let pair = conn["#tup"].as_array().ok_or("conn is not a pair")?;
        conns.push((core_end(&pair[0])?, core_end(&pair[1])?));
    }
    Ok(Some((CoreSlice { objs, conns }, attempt)))
}

/// Parses a frozen dpdmux edge trace into its per-state [`CoreSlice`]s, each with its announced
/// [`CoreAttempt`]; `None` is a `.fail()` step, the disabled-guard sentinel.
///
/// # Errors
///
/// Returns a description of the first structural mismatch or an unknown family, attempt, or
/// blocker tag.
pub fn parse_core_trace(json: &str) -> Result<Vec<Option<(CoreSlice, CoreAttempt)>>, String> {
    let root: Value = serde_json::from_str(json).map_err(|e| e.to_string())?;
    field(&root, "states")?
        .as_array()
        .ok_or("trace has no states")?
        .iter()
        .map(core_slice)
        .collect()
}
