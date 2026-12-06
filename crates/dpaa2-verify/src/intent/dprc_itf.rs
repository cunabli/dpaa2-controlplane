//! Reader for frozen dprc-lifecycle ITF traces (`models/traces/families/dprc/*.itf.json`,
//! emitted by `models/families/dprc_lifecycle.qnt` module `dprc_lifecycle` via `pnpm
//! model:freeze-dprc`).
//!
//! Unlike the intent trace (one state feeding the pure `compile`, `intent_itf.rs`), a
//! dprc trace is a *stepped machine* run: the `world` var walks a directed sequence of
//! container states. This reader reduces each frozen state to a `WorldView` built
//! from the real [`dpaa2_api::families::dprc`] value types, so `tests/dprc_replay.rs` can drive
//! the task-2.1 typestate core through the same transitions and assert the Rust world
//! equals the frozen world at every step. An accepted transition is not named in the ITF;
//! the replayer infers it from the state delta, mirroring `dprc_lifecycle.qnt`'s action set
//! (see `dprc_replay.rs`). A refused step names its verb in `lastAttempt`.
//!
//! Mapping (the only place the two encodings are reconciled) — every sum tag is the
//! Rust variant name verbatim (the ADR-0014 lint-bijection makes them identical
//! spellings), so the decode is a direct tag match:
//! - `ContainerState` incl. `Plugged(VfioBind)`, `Outcome`/`Refusal`, `ResidentKind`,
//!   `VfioBind` ⇒ the [`dpaa2_api::families::dprc`] enums of the same name;
//! - `Resident { id, kind, plugged }` ⇒ a `ResidentId`-keyed `Resident` entry;
//! - `Attempt`/`Verb` ⇒ `Attempt`/`AttemptedVerb`, the resident id as a `ResidentId`;
//! - `#bigint` strings ⇒ `u32` (`itf::num`).
//!
//! The ghost fields `createdByUs` and `labelVoided` are not replayed: the model marks them
//! model-only knowledge outside the Rust twin, kept so DPRC-I12 can speak in state (ADR-0002).

use std::collections::BTreeMap;

use serde_json::Value;

use dpaa2_api::core::types::ConstructName;
use dpaa2_api::families::dprc::{
    ContainerState, Identity, Options, Outcome, Refusal, Resident, ResidentId, ResidentKind,
    VfioBind,
};

use crate::itf::{field, num, set_items, tag, text};

/// The comparable projection of one frozen `world` state (`dprc_lifecycle.qnt` `type World`):
/// the child container plus the parent's residents, the recorded outcome and attempt. Built
/// from the real [`dpaa2_api::families::dprc`] types so the replay's `==` against a Rust-driven
/// container is the whole conformance check.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct WorldView {
    /// The child container's lifecycle phase (with the VFIO bind for `Plugged`).
    pub phase: ContainerState,
    /// The child's pool-assigned identity (DPRC-I10).
    pub identity: Identity,
    /// The child's create-time option mask.
    pub options: Options,
    /// The child's MC label.
    pub label: ConstructName,
    /// The child's residents, keyed by id.
    pub residents: BTreeMap<ResidentId, Resident>,
    /// The parent's residents — the eviction destination.
    pub parent_residents: BTreeMap<ResidentId, Resident>,
    /// The recorded outcome of the transition that produced this state.
    pub last_outcome: Outcome,
    /// The verb the transition tried when it was refused (bead dpaa2-controlplane-t799.8.3).
    pub last_attempt: Attempt,
}

/// The verb a refused step tried (`dprc_lifecycle.qnt` `type Verb`), the resident id on the
/// five resident verbs. Named apart from `dpaa2_api::plan::dprc::Verb`, which has four.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum AttemptedVerb {
    /// `spawnGrandchild`.
    SpawnChild,
    /// `createResidentAt`.
    CreateResident(ResidentId),
    /// `assignResidentInAt`.
    AssignResident(ResidentId),
    /// `moveResidentOutAt`.
    MoveResidentOut(ResidentId),
    /// `plugResidentAt`.
    PlugResident(ResidentId),
    /// `unplugResidentAt`.
    UnplugResident(ResidentId),
    /// `connectEndpoints`.
    Connect,
    /// `destroyContainer`.
    DestroyContainer,
}

/// The recorded attempt (`dprc_lifecycle.qnt` `type Attempt`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Attempt {
    /// Beside an accepted outcome.
    NoAttempt,
    /// Beside a refused outcome: the verb refused.
    VerbAttempt(AttemptedVerb),
}

/// The `bool` at an ITF record field.
fn boolean(v: &Value) -> Result<bool, String> {
    v.as_bool().ok_or_else(|| format!("not a bool: {v}"))
}

/// A `VfioBind` sum value (`dprc_lifecycle.qnt` `type VfioBind`).
fn vfio_bind(v: &Value) -> Result<VfioBind, String> {
    match tag(v)? {
        "Unbound" => Ok(VfioBind::Unbound),
        "BoundVfioFslMc" => Ok(VfioBind::BoundVfioFslMc),
        other => Err(format!("unknown VfioBind tag `{other}`")),
    }
}

/// A `ContainerState` sum value (`dprc_lifecycle.qnt` `type ContainerState`).
fn container_state(v: &Value) -> Result<ContainerState, String> {
    Ok(match tag(v)? {
        "Declared" => ContainerState::Declared,
        "Created" => ContainerState::Created,
        "Populated" => ContainerState::Populated,
        "Plugged" => ContainerState::Plugged(vfio_bind(&v["value"])?),
        "Locked" => ContainerState::Locked,
        "Emptied" => ContainerState::Emptied,
        "Destroyed" => ContainerState::Destroyed,
        other => return Err(format!("unknown ContainerState tag `{other}`")),
    })
}

/// A `ResidentKind` sum value (`dprc_lifecycle.qnt` `type ResidentKind`).
fn resident_kind(v: &Value) -> Result<ResidentKind, String> {
    match tag(v)? {
        "CreatedIn" => Ok(ResidentKind::CreatedIn),
        "AssignedIn" => Ok(ResidentKind::AssignedIn),
        other => Err(format!("unknown ResidentKind tag `{other}`")),
    }
}

/// A `Refusal` sum value (`dprc_lifecycle.qnt` `type Refusal`).
fn refusal(v: &Value) -> Result<Refusal, String> {
    match tag(v)? {
        "SpawnViolation" => Ok(Refusal::SpawnViolation),
        "AllocViolation" => Ok(Refusal::AllocViolation),
        "TopologyLockGate" => Ok(Refusal::TopologyLockGate),
        other => Err(format!("unknown Refusal tag `{other}`")),
    }
}

/// An `Outcome` sum value (`dprc_lifecycle.qnt` `type Outcome`).
fn outcome(v: &Value) -> Result<Outcome, String> {
    match tag(v)? {
        "Accepted" => Ok(Outcome::Accepted),
        "Refused" => Ok(Outcome::Refused(refusal(&v["value"])?)),
        other => Err(format!("unknown Outcome tag `{other}`")),
    }
}

/// The resident id payload of a resident verb.
fn verb_resident(v: &Value) -> Result<ResidentId, String> {
    num(field(v, "value")?)
        .map(ResidentId::new)
        .map_err(|e| format!("verb `{}` payload: {e}", tag(v).unwrap_or_default()))
}

/// The empty payload of a unit verb.
fn verb_unit(v: &Value) -> Result<(), String> {
    if v["value"] == serde_json::json!({ "#tup": [] }) {
        Ok(())
    } else {
        Err(format!(
            "verb `{}` payload is not empty: {}",
            tag(v).unwrap_or_default(),
            v["value"]
        ))
    }
}

/// A `Verb` sum value (`dprc_lifecycle.qnt` `type Verb`).
fn attempted_verb(v: &Value) -> Result<AttemptedVerb, String> {
    Ok(match tag(v)? {
        "SpawnChild" => verb_unit(v).map(|()| AttemptedVerb::SpawnChild)?,
        "CreateResident" => AttemptedVerb::CreateResident(verb_resident(v)?),
        "AssignResident" => AttemptedVerb::AssignResident(verb_resident(v)?),
        "MoveResidentOut" => AttemptedVerb::MoveResidentOut(verb_resident(v)?),
        "PlugResident" => AttemptedVerb::PlugResident(verb_resident(v)?),
        "UnplugResident" => AttemptedVerb::UnplugResident(verb_resident(v)?),
        "Connect" => verb_unit(v).map(|()| AttemptedVerb::Connect)?,
        "DestroyContainer" => verb_unit(v).map(|()| AttemptedVerb::DestroyContainer)?,
        other => return Err(format!("unknown Verb tag `{other}`")),
    })
}

/// An `Attempt` sum value (`dprc_lifecycle.qnt` `type Attempt`).
fn attempt(v: &Value) -> Result<Attempt, String> {
    match tag(v)? {
        "NoAttempt" => Ok(Attempt::NoAttempt),
        "VerbAttempt" => Ok(Attempt::VerbAttempt(attempted_verb(field(v, "value")?)?)),
        other => Err(format!("unknown Attempt tag `{other}`")),
    }
}

/// One `Resident` record (`dprc_lifecycle.qnt` `type Resident`) as an id-keyed entry.
fn resident(v: &Value) -> Result<(ResidentId, Resident), String> {
    Ok((
        ResidentId::new(num(field(v, "id")?)?),
        Resident {
            kind: resident_kind(field(v, "kind")?)?,
            plugged: boolean(field(v, "plugged")?)?,
        },
    ))
}

/// A `Set[Resident]` as an id-keyed map.
fn residents(v: &Value) -> Result<BTreeMap<ResidentId, Resident>, String> {
    set_items(v)?.iter().map(resident).collect()
}

/// The option mask record (`dprc_lifecycle.qnt` `type Options`).
fn options(v: &Value) -> Result<Options, String> {
    Ok(Options {
        spawn: boolean(field(v, "spawn")?)?,
        alloc: boolean(field(v, "alloc")?)?,
        obj_create: boolean(field(v, "objCreate")?)?,
        topology_changes: boolean(field(v, "topologyChanges")?)?,
    })
}

/// The identity record (`dprc_lifecycle.qnt` `type Identity`).
fn identity(v: &Value) -> Result<Identity, String> {
    Ok(Identity {
        icid: num(field(v, "icid")?)?,
        portal_id: num(field(v, "portalId")?)?,
    })
}

/// One frozen `world` state as a [`WorldView`].
fn world_view(w: &Value) -> Result<WorldView, String> {
    let child = field(w, "child")?;
    Ok(WorldView {
        phase: container_state(field(child, "phase")?)?,
        identity: identity(field(child, "identity")?)?,
        options: options(field(child, "options")?)?,
        label: ConstructName::from(text(field(child, "label")?)?),
        residents: residents(field(child, "residents")?)?,
        parent_residents: residents(field(w, "parentResidents")?)?,
        last_outcome: outcome(field(w, "lastOutcome")?)?,
        last_attempt: attempt(field(w, "lastAttempt")?)?,
    })
}

/// Parses a frozen dprc-lifecycle trace into its per-state [`WorldView`]s.
///
/// # Errors
///
/// Returns a description of the first structural mismatch — a trace not produced by
/// `models/families/dprc_lifecycle.qnt` (missing `world`/`child` fields, or a tag the mapping
/// layer does not recognise).
pub fn parse_dprc_trace(json: &str) -> Result<Vec<WorldView>, String> {
    let root: Value = serde_json::from_str(json).map_err(|e| e.to_string())?;
    field(&root, "states")?
        .as_array()
        .ok_or("trace has no states")?
        .iter()
        .map(|state| world_view(field(state, "world")?))
        .collect()
}
