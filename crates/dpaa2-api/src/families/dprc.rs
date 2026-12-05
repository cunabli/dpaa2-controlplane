//! The child-DPRC container lifecycle as compile-time typestates — the Rust twin
//! of the Quint lifecycle sum (`models/families/dprc_lifecycle.qnt` module `dprc_lifecycle`).
//!
//! Filed under `families/` as the per-family vocabulary tile whose `families/dprc.rs`
//! path mirrors that `models/families/dprc.qnt` quint twin one-to-one (ADR-0018).
//!
//! Authored model-first (quint-is-the-spec): the sums, payloads and phase set here
//! are structurally isomorphic to the Quint sum, and the ADR-0002 §3 law binds them
//! — same cases, same payloads, same guard semantics; names converge on readable
//! English on both surfaces. The state sum is the parity-tested artifact
//! ([`ContainerState`]); the *transitions* are a refinement of the model's runtime
//! guards (design D3; ADR-0002): the two orderings the reconciler delta requires unrepresentable
//! are enforced at the type level, while the guards the model expresses over runtime
//! data stay runtime refusals recording an [`Outcome`].
//!
//! # Compile-time vs. runtime boundary (design D3; ADR-0002, reconciler delta)
//!
//! *Unrepresentable at compile time* — the container-phase orderings:
//! - **Populate only while unplugged / plug-then-assign**: [`Container::create_resident`]
//!   and [`Container::assign_in`] exist only on the unplugged faces ([`Created`],
//!   [`Populated`]) via the [`UnpluggedFace`] bound. [`Container<Plugged>`] has no
//!   such method, so assigning into a plugged container — and thus the plug-then-assign
//!   ordering — does not type-check. See the `compile_fail` witness on [`Container::plug`].
//!
//! *Runtime guards recording an [`Outcome`]* — facts the model carries as runtime
//! data, kept runtime so the twin stays isomorphic (lifting them to types would
//! diverge structurally from the model's `Resident { plugged: bool }` / `Options`):
//! - **Plugged-move** (DPRC-I3): a resident's plugged state is a per-resident runtime
//!   bool, not a container typestate — [`Container::move_out`] refuses
//!   [`Refusal::TopologyLockGate`] and leaves membership unchanged.
//! - **Permission matrix** (0x6/0x8/0x4): the `spawn`/`alloc`/`topology_changes` bits
//!   are runtime [`Options`] data.
//! - **Destroy of a container holding a plugged resident** is a disabled precondition
//!   (MC `-EBUSY`), reported [`Teardown::ResidentPlugged`], never one of the three
//!   matrix refusals.
//! - **Child-only id uniqueness**: residents are keyed by [`ResidentId`] in a
//!   per-container [`BTreeMap`], so a duplicate id within *this* container is rejected
//!   ([`ResidentStep::Duplicate`]) — while re-creating in the child an id previously
//!   moved out into the parent is permitted, exactly DPRC-I1's eviction-boundary
//!   character (`dprc_lifecycle.qnt` `createResidentAt`/`assignResidentInAt` guard duplicates
//!   `world.child.residents` only, never `parentResidents`).
//!
//! The [`Locked`] phase keeps its refusable transitions *enabled but refusing*
//! (they return [`Outcome::Refused`], matching the model's enabled-then-`Refused`
//! shape), while [`Plugged`] *omits* `assign`/`create` entirely — two different
//! mechanisms for the two different reasons above.

use std::collections::BTreeMap;

use crate::core::model::ObjectRef;
use crate::core::types::ConstructName;
use crate::plan::connect::{PostBindCreate, WireEnd, WireResidue, WireTransition};

// ---- the four (plus [`Outcome`]) model sums, each lint-bijected to `dprc_lifecycle.qnt` ----

/// The kernel-side VFIO bind state, carried only on the [`Plugged`] face
/// (`dprc_lifecycle.qnt` `type VfioBind`). A DPRC's plugged state is not restool-mutable
/// (`docs/baseline/dprc.md` "Lifecycle ordering", V-POOL-1 rev 2); binding to
/// `vfio-fsl-mc` is the kernel lever, meaningful only while the container is
/// [`Plugged`], so it lives inside that marker — a two-case enum, not a `bool`
/// (ADR-0002 §3).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VfioBind {
    /// Handed to the kernel but not bound to a userspace VFIO driver.
    Unbound,
    /// Bound to `vfio-fsl-mc` — the kernel lever for userspace passthrough.
    BoundVfioFslMc,
}

/// The [`VfioBind`] variant names, in declaration order — the Rust copy of the
/// `dprc_lifecycle.qnt` `type VfioBind` cases as a `&str` list (ADR-0014: an enumeration that
/// restates the model is a linted copy, kept honest by the exhaustive `match` in
/// [`VfioBind::name`]).
pub const VFIO_BIND_VARIANTS: [&str; 2] = ["Unbound", "BoundVfioFslMc"];

/// The `vfio-fsl-mc` driver name — the value written to a child DPRC's
/// `driver_override` and the driver it binds to (`docs/baseline/dprc.md`
/// "Kernel-defined semantics": `vfio-fsl-mc` has no match table, so `driver_override`
/// is the only bind path). The single core-side sentinel; the southbound
/// [`KernelControl`](crate::contract::KernelControl) reads it, never spelling its own copy
/// (adapters report, never judge — the classification rule and its sentinel live once,
/// here).
pub const VFIO_FSL_MC_DRIVER: &str = "vfio-fsl-mc";

/// The default DPRC driver a container is eligible for once its `driver_override` is
/// cleared (`docs/baseline/dprc.md` "Binding": `fsl_mc_dprc` binds every DPRC). The
/// unbind scenario's post-state observable.
pub const FSL_MC_DPRC_DRIVER: &str = "fsl_mc_dprc";

impl VfioBind {
    /// This variant's name, the token [`VFIO_BIND_VARIANTS`] lists. The exhaustive
    /// `match` ties that list to the enum (ADR-0014).
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Unbound => "Unbound",
            Self::BoundVfioFslMc => "BoundVfioFslMc",
        }
    }

    /// Judge a raw observed bound-driver name — what the sysfs `driver` link reports,
    /// or `None` when the DPRC has no driver — into the bind state (design D4/D5 (ADR-0003): the
    /// adapter reports the raw name, the core judges it). Only [`VFIO_FSL_MC_DRIVER`]
    /// is [`Self::BoundVfioFslMc`]; every other driver (or none) reads [`Self::Unbound`],
    /// because this is the userspace-passthrough face, not a general "has a driver" test.
    #[must_use]
    pub fn classify(bound_driver: Option<&str>) -> Self {
        if bound_driver == Some(VFIO_FSL_MC_DRIVER) {
            Self::BoundVfioFslMc
        } else {
            Self::Unbound
        }
    }
}

/// A resident's origin, which decides its fate under the eviction law
/// (`dprc_lifecycle.qnt` `type ResidentKind`; ADR-0007 §3).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResidentKind {
    /// Created by this container: released (destroyed) with it.
    CreatedIn,
    /// Moved in from elsewhere: evicted one hop up into the parent, unplugged.
    AssignedIn,
}

/// The [`ResidentKind`] variant names, in declaration order — the Rust copy of the
/// `dprc_lifecycle.qnt` `type ResidentKind` cases (ADR-0014, tied by [`ResidentKind::name`]).
pub const RESIDENT_KIND_VARIANTS: [&str; 2] = ["CreatedIn", "AssignedIn"];

impl ResidentKind {
    /// This variant's name, the token [`RESIDENT_KIND_VARIANTS`] lists (ADR-0014).
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::CreatedIn => "CreatedIn",
            Self::AssignedIn => "AssignedIn",
        }
    }
}

/// The three distinct refusals of the DPRC permission matrix (`dprc_lifecycle.qnt`
/// `type Refusal`; `docs/baseline/dprc.md` unknown-register #3, V-DPRC-2/6).
///
/// A reconciler must read three distinct MC statuses and never collapse them to one
/// denial (design D4; ADR-0003): the status carries which option bit refused. This is a
/// *distinct* vocabulary from [`crate::intent::refuse::Refusal`] (the intent-compile refusal
/// set) — the containment matrix and the intent compiler judge different things, so
/// they do not share a type (adapters report, never judge: the classification and its
/// [`Refusal::mc_status`] sentinels live once, here, core-side).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    /// MC `0x6` Configuration error — `SPAWN_ALLOWED` absent.
    SpawnViolation,
    /// MC `0x8` No resources — `ALLOC_ALLOWED` absent (the child cannot draw pool ids).
    AllocViolation,
    /// MC `0x4` No privilege — `TOPOLOGY_CHANGES` absent, a lock strip, or a plugged-move.
    TopologyLockGate,
}

/// MC status `0x0`: the accepted outcome (`dprc_lifecycle.qnt` `mcStatus`).
pub const MC_STATUS_OK: u8 = 0;
/// MC status `0x4` No privilege — [`Refusal::TopologyLockGate`].
pub const MC_STATUS_NO_PRIVILEGE: u8 = 4;
/// MC status `0x6` Configuration error — [`Refusal::SpawnViolation`].
pub const MC_STATUS_CONFIG_ERROR: u8 = 6;
/// MC status `0x8` No resources — [`Refusal::AllocViolation`].
pub const MC_STATUS_NO_RESOURCES: u8 = 8;

/// The [`Refusal`] variant names, in declaration order — the Rust copy of the
/// `dprc_lifecycle.qnt` `type Refusal` cases (ADR-0014, tied by [`Refusal::name`]).
pub const REFUSAL_VARIANTS: [&str; 3] = ["SpawnViolation", "AllocViolation", "TopologyLockGate"];

impl Refusal {
    /// This variant's name, the token [`REFUSAL_VARIANTS`] lists (ADR-0014).
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::SpawnViolation => "SpawnViolation",
            Self::AllocViolation => "AllocViolation",
            Self::TopologyLockGate => "TopologyLockGate",
        }
    }

    /// The MC status code this refusal reports — the single core-side sentinel
    /// mapping (design D4; ADR-0003; `dprc_lifecycle.qnt` `mcStatus`). A reconciler reads three distinct
    /// values, never one collapsed denial.
    #[must_use]
    pub const fn mc_status(self) -> u8 {
        match self {
            Self::SpawnViolation => MC_STATUS_CONFIG_ERROR,
            Self::AllocViolation => MC_STATUS_NO_RESOURCES,
            Self::TopologyLockGate => MC_STATUS_NO_PRIVILEGE,
        }
    }

    /// Recovers the refusal a raw MC status byte carries — the inverse of
    /// [`mc_status`](Self::mc_status), the single core-side sentinel decode (design D4; ADR-0003).
    /// A southbound [`Error::McStatus`](crate::core::error::Error::McStatus) carries only the byte;
    /// this turns it back into the discriminated shape a reconciler attributes with
    /// [`attribute_mc`](crate::plan::dprc::attribute_mc), keeping the classification
    /// core-side, never in the adapter. A status outside `0x4/0x6/0x8` is `None` — an
    /// unknown code is not silently collapsed into one of the three known shapes.
    #[must_use]
    pub const fn from_status(status: u8) -> Option<Self> {
        match status {
            MC_STATUS_CONFIG_ERROR => Some(Self::SpawnViolation),
            MC_STATUS_NO_RESOURCES => Some(Self::AllocViolation),
            MC_STATUS_NO_PRIVILEGE => Some(Self::TopologyLockGate),
            _ => None,
        }
    }
}

/// The recorded outcome of a guarded transition (`dprc_lifecycle.qnt` `type Outcome`): the
/// `lastOutcome` the model records — a taken transition that either applied
/// ([`Outcome::Accepted`]) or was refused and left the container unchanged
/// ([`Outcome::Refused`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[must_use]
pub enum Outcome {
    /// The transition applied.
    Accepted,
    /// The transition was refused; the container is unchanged.
    Refused(Refusal),
}

/// The [`Outcome`] variant names, in declaration order — the Rust copy of the
/// `dprc_lifecycle.qnt` `type Outcome` cases (ADR-0014, tied by [`Outcome::name`]; Rule 9:
/// a two-entry model copy is bijected too).
pub const OUTCOME_VARIANTS: [&str; 2] = ["Accepted", "Refused"];

impl Outcome {
    /// This variant's name, the token [`OUTCOME_VARIANTS`] lists (ADR-0014).
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Accepted => "Accepted",
            Self::Refused(_) => "Refused",
        }
    }

    /// The MC status this outcome reports (`dprc_lifecycle.qnt` `mcStatus`): `0x0` accepted, or
    /// the refusal's `0x4`/`0x6`/`0x8`.
    #[must_use]
    pub const fn mc_status(self) -> u8 {
        match self {
            Self::Accepted => MC_STATUS_OK,
            Self::Refused(r) => r.mc_status(),
        }
    }
}

/// The container lifecycle phase as a runtime sum — the parity-tested twin of
/// `dprc_lifecycle.qnt` `type ContainerState` (design D3; ADR-0002): `Declared -> Created -> Populated
/// -> Plugged | Locked -> Emptied -> Destroyed`, VFIO bind state carried only on the
/// [`Plugged`] face. Observed via [`Container::phase`]; the typestate markers
/// ([`Declared`] … [`Destroyed`]) each project to one of these cases.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ContainerState {
    /// Intent exists; no MC object yet.
    Declared,
    /// `dprc_create` done; empty; unplugged.
    Created,
    /// Holds residents; unplugged; the assign-only face.
    Populated,
    /// Kernel-active; VFIO bind state carried here.
    Plugged(VfioBind),
    /// `set-locked 1`: the sub-hierarchy is locked.
    Locked,
    /// Residents evicted/released; ready to destroy.
    Emptied,
    /// The MC object is gone.
    Destroyed,
}

/// The [`ContainerState`] variant names, in declaration order — the Rust copy of the
/// `dprc_lifecycle.qnt` `type ContainerState` cases (ADR-0014, tied by [`ContainerState::name`]
/// and, at the type level, by the typestate markers' [`Phase::NAME`]).
pub const CONTAINER_STATES: [&str; 7] = [
    "Declared",
    "Created",
    "Populated",
    "Plugged",
    "Locked",
    "Emptied",
    "Destroyed",
];

impl ContainerState {
    /// This variant's name, the token [`CONTAINER_STATES`] lists (ADR-0014). The
    /// [`Plugged`] payload does not change the case name.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Declared => "Declared",
            Self::Created => "Created",
            Self::Populated => "Populated",
            Self::Plugged(_) => "Plugged",
            Self::Locked => "Locked",
            Self::Emptied => "Emptied",
            Self::Destroyed => "Destroyed",
        }
    }

    /// Judge a child DPRC's raw observed residents into its lifecycle state — the core
    /// owns the Created-vs-Populated rule, the shim only reports the residents it read
    /// (the sibling seam of [`VfioBind::classify`]; adapters report, never judge — review
    /// M2, PASS3-F1). Restool's `dprc show` of a child DPRC only ever surfaces the two
    /// unplugged, assignable faces: a restool-made child is never plugged and lock is not
    /// in the listing (`docs/baseline/dprc.md` membership rows + "Attribute mutability",
    /// V-POOL-1 rev 2). So an empty child reads [`Self::Created`], a populated one
    /// [`Self::Populated`] — the `dprc_lifecycle.qnt` `unpluggedFace` split.
    #[must_use]
    pub fn classify(residents: &BTreeMap<ObjectRef, ObservedResident>) -> Self {
        if residents.is_empty() {
            Self::Created
        } else {
            Self::Populated
        }
    }
}

// ---- the container's create-time-immutable identity and option mask ----

/// Pool-assigned container identity (`dprc_lifecycle.qnt` `type Identity`): `icid` (IOMMU
/// isolation context) and MC portal id, assigned once at create and never rewritten
/// (DPRC-I10; `docs/baseline/dprc.md` "Attribute mutability": create-time-immutable).
/// Immutability is by construction — a [`Container`] sets it in [`Container::create`]
/// and no transition exposes a setter.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Identity {
    /// IOMMU isolation context id.
    pub icid: u32,
    /// MC command-portal id.
    pub portal_id: u32,
}

/// The pool-assigned identity stand-in (`dprc_lifecycle.qnt` `POOL_IDENTITY`): the point is
/// that no transition rewrites it (DPRC-I10), not the specific numbers.
pub const POOL_IDENTITY: Identity = Identity {
    icid: 100,
    portal_id: 5,
};

/// The per-option-bit permission mask (`dprc_lifecycle.qnt` `type Options`;
/// `docs/baseline/dprc.md` create details). Create-time-immutable like [`Identity`]
/// (DPRC-I10).
//
// The mask is four independent permission bits mirroring the MC `dprc_cfg` option
// word; a bit-per-field struct is the faithful transcription of the model's record,
// so the four-bool shape is deliberate, not a modelling smell.
#[allow(clippy::struct_excessive_bools)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Options {
    /// `SPAWN_ALLOWED`: may spawn grandchild containers. Absent => [`Refusal::SpawnViolation`].
    pub spawn: bool,
    /// `ALLOC_ALLOWED`: may draw pool ids for created residents. Absent => [`Refusal::AllocViolation`].
    pub alloc: bool,
    /// `OBJ_CREATE_ALLOWED`: modeled for completeness; restool never issues on the
    /// child's own portal, so it never refuses through this project (`dprc_lifecycle.qnt` note).
    pub obj_create: bool,
    /// `TOPOLOGY_CHANGES_ALLOWED`: may `connect`/`disconnect` on this container.
    /// Absent (the child default) => [`Refusal::TopologyLockGate`].
    pub topology_changes: bool,
}

impl Options {
    /// The child-DPRC default option mask (`dprc_lifecycle.qnt` `DEFAULT_OPTIONS`, DPRC-I4):
    /// the four restool defaults; `TOPOLOGY_CHANGES` belongs to the root, not a child.
    pub const DEFAULT: Self = Self {
        spawn: true,
        alloc: true,
        obj_create: true,
        topology_changes: false,
    };
}

// ---- residents ----

/// A resident object's id — the child-container-local key that keys the per-container
/// [`BTreeMap`] and so gives child-only uniqueness by construction (see the module
/// note on DPRC-I1). Any MC object family may be a resident, so this is a bare index,
/// not a family-tagged handle.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ResidentId(u32);

impl ResidentId {
    /// Wraps a raw resident id.
    #[must_use]
    pub const fn new(id: u32) -> Self {
        Self(id)
    }

    /// The raw id — the last-resort accessor for a map key or comparison.
    #[must_use]
    pub const fn into_inner(self) -> u32 {
        self.0
    }
}

impl From<u32> for ResidentId {
    fn from(id: u32) -> Self {
        Self(id)
    }
}

impl core::fmt::Display for ResidentId {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "resident.{}", self.0)
    }
}

impl core::fmt::Debug for ResidentId {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "{self}")
    }
}

/// A resident of a container (`dprc_lifecycle.qnt` `type Resident`), keyed elsewhere by
/// [`ResidentId`]. Its [`ResidentKind`] decides its eviction fate; `plugged` is the
/// per-resident runtime bit the plugged-move guard (DPRC-I3) reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Resident {
    /// Origin, deciding the eviction fate (ADR-0007 §3).
    pub kind: ResidentKind,
    /// Whether the resident is handed to a driver (`assign --plugged=1`).
    pub plugged: bool,
}

/// A resident as the southbound shim can actually observe it — origin is unobservable
/// through restool (a `dprc show` row carries a plugged bit, never who created the
/// object), so [`Self::origin`] is `None` until an origin-bearing face arrives; the shim
/// never invents [`ResidentKind::CreatedIn`] (review M2, PASS3-F2; ADR-0007 note
/// 2026-09-15). The core predicts the eviction post-state conservatively from this
/// (`predict_eviction`), unlike the model-twin [`Resident`] whose origin is always known.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ObservedResident {
    /// The origin if the observation could establish it; `None` when unobservable.
    pub origin: Option<ResidentKind>,
    /// Whether the resident is handed to a driver (the `dprc show` plugged column).
    pub plugged: bool,
}

/// The eviction destination — the parent container's residents (`dprc_lifecycle.qnt`
/// `World.parentResidents`). The one hop up an [`ResidentKind::AssignedIn`] resident
/// takes when its container is destroyed or emptied.
#[derive(Debug, Clone, Default)]
pub struct Parent {
    residents: BTreeMap<ResidentId, Resident>,
}

impl Parent {
    /// An empty parent.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// The resident with this id, if the parent holds it.
    #[must_use]
    pub fn get(&self, id: ResidentId) -> Option<&Resident> {
        self.residents.get(&id)
    }

    /// Whether the parent holds a resident with this id.
    #[must_use]
    pub fn contains(&self, id: ResidentId) -> bool {
        self.residents.contains_key(&id)
    }

    /// The parent's residents, keyed by id.
    #[must_use]
    pub fn residents(&self) -> &BTreeMap<ResidentId, Resident> {
        &self.residents
    }
}

// ---- typestate markers (one per `ContainerState` case) ----

/// A lifecycle phase marker — the type-level projection of one [`ContainerState`]
/// case. Implementors carry exactly what the Quint case carries (nothing, or
/// [`Plugged`]'s [`VfioBind`]), keeping the type set structurally isomorphic to the
/// model sum (ADR-0002 §3).
pub trait Phase {
    /// The phase name, equal to the matching [`CONTAINER_STATES`] entry — the
    /// type-level half of the ADR-0014 tie parity asserts against the enum.
    const NAME: &'static str;

    /// This phase projected to the observable [`ContainerState`] (reading the VFIO
    /// bind for [`Plugged`]).
    fn as_state(&self) -> ContainerState;
}

/// An active, mutable-label phase (`dprc_lifecycle.qnt` `isActive`): every phase but
/// [`Declared`] and [`Destroyed`]. Grants [`Container::set_label`] and
/// [`Container::bus_remove_event`].
pub trait Active: Phase {}

/// An unplugged, assignable face (`dprc_lifecycle.qnt` `unpluggedFace`): [`Created`] and
/// [`Populated`]. Grants the assign-class transitions — this bound is the compile-time
/// enforcement of "assign only while unplugged".
pub trait UnpluggedFace: Active {}

/// A non-locked, kernel-reachable face — [`Created`], [`Populated`], [`Plugged`]:
/// the faces where `connect`/`empty`/`destroy` engage the containment law rather than
/// being lock-stripped.
pub trait LiveFace: Active {}

/// A non-locked face that manages resident plug state — [`Populated`] and
/// [`Plugged`]: the faces holding residents to plug/unplug/move without a lock strip.
pub trait UnlockedHolder: Active {}

macro_rules! phase_marker {
    ($(#[$meta:meta])* $name:ident) => {
        $(#[$meta])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub struct $name;

        impl Phase for $name {
            const NAME: &'static str = stringify!($name);
            fn as_state(&self) -> ContainerState {
                ContainerState::$name
            }
        }
    };
}

phase_marker! {
    /// Intent exists; no MC object yet. Not [`Active`] — a declared container has no
    /// label to repair and no residents.
    Declared
}
phase_marker! {
    /// `dprc_create` done; empty; unplugged.
    Created
}
phase_marker! {
    /// Holds residents; unplugged; the assign-only face.
    Populated
}
phase_marker! {
    /// `set-locked 1`: the sub-hierarchy is locked; the create/destroy/assign/plug
    /// classes are stripped ([`Refusal::TopologyLockGate`]) while `set-label` survives.
    Locked
}
phase_marker! {
    /// Residents evicted/released; ready to destroy.
    Emptied
}
phase_marker! {
    /// The MC object is gone.
    Destroyed
}

/// Kernel-active; carries the [`VfioBind`] state (the Quint `Plugged(VfioBind)`
/// payload). Constructed only by [`Container::plug`]; the bind is read via
/// [`Container::vfio`] and driven by [`Container::bind_vfio`]/[`Container::unbind_vfio`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Plugged {
    bind: VfioBind,
}

impl Phase for Plugged {
    const NAME: &'static str = "Plugged";
    fn as_state(&self) -> ContainerState {
        ContainerState::Plugged(self.bind)
    }
}

impl Active for Created {}
impl Active for Populated {}
impl Active for Plugged {}
impl Active for Locked {}
impl Active for Emptied {}

impl UnpluggedFace for Created {}
impl UnpluggedFace for Populated {}

impl LiveFace for Created {}
impl LiveFace for Populated {}
impl LiveFace for Plugged {}

impl UnlockedHolder for Populated {}
impl UnlockedHolder for Plugged {}

// ---- transition result types (isomorphic to the model's guarded control flow) ----

/// The result of an assign-class transition ([`Container::create_resident`],
/// [`Container::assign_in`]) on an [`UnpluggedFace`]. Three arms mirror the model's
/// control flow: an accepted placement advances to [`Populated`], a permission/lock
/// refusal records the [`Refusal`] and leaves the source phase `S` unchanged, and a
/// duplicate id is the disabled precondition (`dprc_lifecycle.qnt` `not(residents.exists ...)`,
/// child-only — DPRC-I1 boundary), also unchanged.
#[derive(Debug)]
#[must_use]
pub enum ResidentStep<S: Phase> {
    /// Accepted: the resident was placed; the container is now [`Populated`].
    Placed(Container<Populated>),
    /// Refused with the recorded status; the container is unchanged.
    Refused(Container<S>, Refusal),
    /// Disabled: the id already names a resident of *this* container; unchanged.
    Duplicate(Container<S>, ResidentId),
}

/// The result of a resident-scoped op ([`Container::plug_resident`],
/// [`Container::unplug_resident`], [`Container::move_out`]). Mirrors `lastOutcome`
/// plus the model's disabled precondition (`Inapplicable`), the phase never changing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[must_use]
pub enum ResidentOp {
    /// Accepted: the op applied.
    Done,
    /// Refused with the recorded status; membership/plug-state unchanged.
    Refused(Refusal),
    /// Disabled precondition: no resident with this id in the state the op requires.
    Inapplicable(ResidentId),
}

/// The result of a teardown ([`Container::empty`], [`Container::destroy`]) on a
/// [`LiveFace`]. Either it advances (eviction applied), or a still-plugged resident
/// makes it a disabled precondition — MC `-EBUSY`, modeled as a non-step, not one of
/// the three matrix refusals (`dprc_lifecycle.qnt` `destroyContainer` guard).
#[derive(Debug)]
#[must_use]
pub enum Teardown<Next: Phase, Same: Phase> {
    /// Advanced to the next phase; eviction applied.
    Done(Container<Next>),
    /// Disabled: a resident is still plugged; the container is unchanged.
    ResidentPlugged(Container<Same>),
}

/// The result of [`Container::unlock`] (`dprc_lifecycle.qnt` `unlock`): the phase restored
/// depends on whether the container still holds residents — [`Created`] if empty,
/// else [`Populated`]. A runtime value determines the resulting typestate, so the
/// return is a sum.
#[derive(Debug)]
#[must_use]
pub enum Unlocked {
    /// No residents: restored to [`Created`].
    Empty(Container<Created>),
    /// Residents present: restored to [`Populated`].
    Occupied(Container<Populated>),
}

// ---- the container ----

/// A child DPRC container in lifecycle phase `S` (`dprc_lifecycle.qnt` `type Container`).
///
/// [`identity`](Container::identity) and [`options`](Container::options) are set once
/// at [`create`](Container::create) and never rewritten (DPRC-I10, immutable by
/// construction: the fields are private and no transition takes them). `label` is the
/// one attribute mutable in every active phase, [`Locked`] included (V-DPRC-3).
/// Residents are keyed by [`ResidentId`] so id uniqueness is scoped to this container.
#[derive(Debug, Clone)]
pub struct Container<S: Phase> {
    identity: Identity,
    options: Options,
    label: ConstructName,
    residents: BTreeMap<ResidentId, Resident>,
    state: S,
}

impl<S: Phase> Container<S> {
    /// Carries the create-time-immutable fields forward into the next phase — the one
    /// place a phase change is realized, so `identity`/`options` are never rewritten.
    fn into_phase<T: Phase>(self, state: T) -> Container<T> {
        Container {
            identity: self.identity,
            options: self.options,
            label: self.label,
            residents: self.residents,
            state,
        }
    }

    /// The observable [`ContainerState`] (with the VFIO bind for [`Plugged`]).
    #[must_use]
    pub fn phase(&self) -> ContainerState {
        self.state.as_state()
    }

    /// The pool-assigned, immutable identity (DPRC-I10).
    #[must_use]
    pub fn identity(&self) -> Identity {
        self.identity
    }

    /// The create-time, immutable option mask (DPRC-I10).
    #[must_use]
    pub fn options(&self) -> Options {
        self.options
    }

    /// The container's label.
    #[must_use]
    pub fn label(&self) -> &ConstructName {
        &self.label
    }

    /// The container's residents, keyed by id.
    #[must_use]
    pub fn residents(&self) -> &BTreeMap<ResidentId, Resident> {
        &self.residents
    }
}

impl Container<Declared> {
    /// A freshly declared container: intent exists, no MC object yet (`dprc_lifecycle.qnt`
    /// `init`). Identity is the unassigned stand-in until [`create`](Container::create).
    #[must_use]
    pub fn declare() -> Self {
        Container {
            identity: Identity {
                icid: 0,
                portal_id: 0,
            },
            options: Options::DEFAULT,
            label: ConstructName::empty(),
            residents: BTreeMap::new(),
            state: Declared,
        }
    }

    /// `dprc create`: `Declared -> Created` (`dprc_lifecycle.qnt` `createContainerWith`).
    /// Identity ([`POOL_IDENTITY`]) and the option mask are pool-assigned here, once,
    /// and never rewritten thereafter (DPRC-I10). Always accepted.
    #[must_use]
    pub fn create(self, options: Options) -> Container<Created> {
        Container {
            identity: POOL_IDENTITY,
            options,
            label: self.label,
            residents: self.residents,
            state: Created,
        }
    }
}

impl<S: UnpluggedFace> Container<S> {
    /// Create a resident IN the child (a [`ResidentKind::CreatedIn`] object;
    /// `dprc_lifecycle.qnt` `createResidentAt`). Duplicate id within this container is the
    /// disabled precondition; `ALLOC_ALLOWED` absent => [`Refusal::AllocViolation`]
    /// (`0x8`); otherwise placed, advancing to [`Populated`].
    pub fn create_resident(self, id: ResidentId) -> ResidentStep<S> {
        if self.residents.contains_key(&id) {
            return ResidentStep::Duplicate(self, id);
        }
        if !self.options.alloc {
            return ResidentStep::Refused(self, Refusal::AllocViolation);
        }
        ResidentStep::Placed(self.place(id, ResidentKind::CreatedIn))
    }

    /// Assign a foreign object IN (a [`ResidentKind::AssignedIn`] resident;
    /// `dprc_lifecycle.qnt` `assignResidentInAt`) — valid only on the unplugged face (this
    /// bound). Duplicate id within this container is the disabled precondition;
    /// otherwise placed, advancing to [`Populated`]. No `ALLOC` gate: assign draws no
    /// pool id.
    pub fn assign_in(self, id: ResidentId) -> ResidentStep<S> {
        if self.residents.contains_key(&id) {
            return ResidentStep::Duplicate(self, id);
        }
        ResidentStep::Placed(self.place(id, ResidentKind::AssignedIn))
    }

    /// Places a resident and advances to [`Populated`] (shared accepted path of
    /// [`create_resident`](Self::create_resident)/[`assign_in`](Self::assign_in)).
    fn place(self, id: ResidentId, kind: ResidentKind) -> Container<Populated> {
        let mut next = self.into_phase(Populated);
        next.residents.insert(
            id,
            Resident {
                kind,
                plugged: false,
            },
        );
        next
    }

    /// Spawn a grandchild container (`dprc_lifecycle.qnt` `spawnGrandchild`). `SPAWN_ALLOWED`
    /// absent => [`Refusal::SpawnViolation`] (`0x6`); otherwise accepted. The
    /// grandchild itself is elided (design D5; ADR-0003), so an accept leaves the container
    /// unchanged.
    pub fn spawn_grandchild(&self) -> Outcome {
        if self.options.spawn {
            Outcome::Accepted
        } else {
            Outcome::Refused(Refusal::SpawnViolation)
        }
    }

    /// `set-locked 1`: lock the child and its hierarchy (`dprc_lifecycle.qnt` `lockHierarchy`):
    /// `unplugged face -> Locked`. Always accepted.
    #[must_use]
    pub fn lock(self) -> Container<Locked> {
        self.into_phase(Locked)
    }
}

impl<S: LiveFace> Container<S> {
    /// `connect`/`disconnect` issued ON the child (`dprc_lifecycle.qnt` `connectEndpoints`).
    /// `TOPOLOGY_CHANGES_ALLOWED` absent (the child default) => [`Refusal::TopologyLockGate`]
    /// (`0x4`, V-DPRC-2-TOPO-1); present => accepted. No state change.
    pub fn connect_endpoints(&self) -> Outcome {
        if self.options.topology_changes {
            Outcome::Accepted
        } else {
            Outcome::Refused(Refusal::TopologyLockGate)
        }
    }

    /// Clean empty-first teardown -> [`Emptied`] (`dprc_lifecycle.qnt` `emptyContainer`; the NXP
    /// `destroy_dynamic_dpl` order, ADR-0007 context). A still-plugged resident is the
    /// disabled precondition ([`Teardown::ResidentPlugged`]); otherwise eviction
    /// applies — [`ResidentKind::CreatedIn`] residents released, [`ResidentKind::AssignedIn`]
    /// evicted unplugged into `parent`.
    pub fn empty(self, parent: &mut Parent) -> Teardown<Emptied, S> {
        if self.residents.values().any(|r| r.plugged) {
            return Teardown::ResidentPlugged(self);
        }
        Teardown::Done(self.evict_into(Emptied, parent))
    }

    /// `dprc destroy` (`dprc_lifecycle.qnt` `destroyContainer`; ADR-0007 §3). A non-empty
    /// destroy is a VALID transition: a still-plugged resident is the disabled
    /// precondition (MC `-EBUSY`, [`Teardown::ResidentPlugged`]); otherwise eviction
    /// applies and the container reaches [`Destroyed`], its post-state predicted.
    pub fn destroy(self, parent: &mut Parent) -> Teardown<Destroyed, S> {
        if self.residents.values().any(|r| r.plugged) {
            return Teardown::ResidentPlugged(self);
        }
        Teardown::Done(self.evict_into(Destroyed, parent))
    }

    /// Applies the eviction law (ADR-0007 §3) into `parent` and advances to `target`
    /// with an empty resident set: [`ResidentKind::CreatedIn`] residents are dropped
    /// (released with the container), [`ResidentKind::AssignedIn`] residents are moved
    /// one hop up into `parent`, **unplugged** — the plug bit is cleared so the parent
    /// never tracks a resident as bound that VFIO does not hold (`dprc_lifecycle.qnt`
    /// `evictInto`, DPRC-I1: a created resident never crosses the boundary).
    fn evict_into<T: Phase>(self, target: T, parent: &mut Parent) -> Container<T> {
        for (id, resident) in &self.residents {
            if resident.kind == ResidentKind::AssignedIn {
                parent.residents.insert(
                    *id,
                    Resident {
                        plugged: false,
                        ..*resident
                    },
                );
            }
        }
        let mut next = self.into_phase(target);
        next.residents.clear();
        next
    }
}

impl<S: UnlockedHolder> Container<S> {
    /// Plug a resident (`assign --plugged=1`; `dprc_lifecycle.qnt` `plugResidentAt`) — the
    /// kernel bind/unbind lever on a resident. Applies only to a resident currently
    /// unplugged; otherwise [`ResidentOp::Inapplicable`].
    pub fn plug_resident(&mut self, id: ResidentId) -> ResidentOp {
        self.set_resident_plugged(id, true)
    }

    /// Unplug a resident (`assign --plugged=0`; `dprc_lifecycle.qnt` `unplugResidentAt`).
    /// Applies only to a resident currently plugged; otherwise [`ResidentOp::Inapplicable`].
    pub fn unplug_resident(&mut self, id: ResidentId) -> ResidentOp {
        self.set_resident_plugged(id, false)
    }

    /// Shared body of [`plug_resident`](Self::plug_resident)/[`unplug_resident`](Self::unplug_resident):
    /// flips the plug bit only when it actually changes.
    fn set_resident_plugged(&mut self, id: ResidentId, plugged: bool) -> ResidentOp {
        match self.residents.get_mut(&id) {
            Some(r) if r.plugged != plugged => {
                r.plugged = plugged;
                ResidentOp::Done
            }
            _ => ResidentOp::Inapplicable(id),
        }
    }

    /// Move a resident OUT, one hop up into `parent` (`dprc_lifecycle.qnt` `moveResidentOutAt`).
    /// The plugged-move precondition (DPRC-I3): a plugged resident cannot move =>
    /// [`Refusal::TopologyLockGate`] (`0x4`), membership unchanged. No such resident =>
    /// [`ResidentOp::Inapplicable`]. Otherwise the resident leaves, arriving in the
    /// parent unplugged. This guard is runtime, not compile-time: the resident's plug
    /// bit is per-resident data, and typestating it would diverge from the model's
    /// `Resident { plugged: bool }`.
    pub fn move_out(&mut self, id: ResidentId, parent: &mut Parent) -> ResidentOp {
        let Some(resident) = self.residents.get(&id).copied() else {
            return ResidentOp::Inapplicable(id);
        };
        if resident.plugged {
            return ResidentOp::Refused(Refusal::TopologyLockGate);
        }
        self.residents.remove(&id);
        parent.residents.insert(
            id,
            Resident {
                plugged: false,
                ..resident
            },
        );
        ResidentOp::Done
    }
}

impl Container<Populated> {
    /// Hand the container to the kernel/VFIO: `Populated -> Plugged(Unbound)`
    /// (`dprc_lifecycle.qnt` `plugContainer`). Available only from [`Populated`] — a container
    /// must hold residents before it is plugged, so plugging an empty [`Created`]
    /// container does not type-check.
    ///
    /// The reconciler delta requires plug-then-assign unrepresentable: once plugged,
    /// no assign-class method exists, so the following does not compile.
    ///
    /// ```compile_fail
    /// use dpaa2_api::families::dprc::{Container, Options, ResidentId, ResidentStep};
    /// let created = Container::declare().create(Options::DEFAULT);
    /// let populated = match created.create_resident(ResidentId::new(1)) {
    ///     ResidentStep::Placed(c) => c,
    ///     _ => unreachable!(),
    /// };
    /// let plugged = populated.plug();
    /// // No `assign_in` on `Container<Plugged>`: plug-then-assign is unrepresentable.
    /// let _ = plugged.assign_in(ResidentId::new(2));
    /// ```
    #[must_use]
    pub fn plug(self) -> Container<Plugged> {
        self.into_phase(Plugged {
            bind: VfioBind::Unbound,
        })
    }
}

impl Container<Plugged> {
    /// The VFIO bind state carried on this face.
    #[must_use]
    pub fn vfio(&self) -> VfioBind {
        self.state.bind
    }

    /// Bind `vfio-fsl-mc` (`dprc_lifecycle.qnt` `bindVfio`): `Plugged(Unbound) -> Plugged(Bound)`.
    /// Meaningful only on this face; a no-op if already bound. Always accepted.
    pub fn bind_vfio(&mut self) -> Outcome {
        self.state.bind = VfioBind::BoundVfioFslMc;
        Outcome::Accepted
    }

    /// Unbind `vfio-fsl-mc` (`dprc_lifecycle.qnt` `unbindVfio`): `Plugged(Bound) -> Plugged(Unbound)`.
    /// A no-op if already unbound. Always accepted.
    pub fn unbind_vfio(&mut self) -> Outcome {
        self.state.bind = VfioBind::Unbound;
        Outcome::Accepted
    }
}

// ---- the dpni↔dpni wire-connect order faces (cross-dprc-links design D4) ----

/// A dpni wire end observed kernel-visible in a bound container — the witness the
/// post-bind connect/disconnect face demands (cross-dprc-links design D4; the model's
/// visible-end vs `mcAcceptedInvisibleEnd` split in `models/families/link_lifecycle.qnt`).
/// Minted only by [`VisibleEndpoint::observe`] from a raw observed bus-visible bool — the
/// core judges the observation, the sibling of [`VfioBind::classify`] (adapters report,
/// never judge). The field is private, so a witness exists only where a scan saw the end
/// visible: visible by construction, the constructor being [`observe`](Self::observe). A
/// post-bind create is MC-accepted but kernel-invisible (the `DeferredVisibility` of
/// cross-dprc-links task 3.4), so it mints no witness and cannot be named in the post-bind
/// face.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct VisibleEndpoint(WireEnd);

impl VisibleEndpoint {
    /// Mint the witness from an observation of a wire end: `Some` only when the scan
    /// reported the end kernel-visible (`busVisible` in the model), else `None`. The sole
    /// constructor, so "visible by construction" holds via the private field.
    #[must_use]
    pub fn observe(end: WireEnd, bus_visible: bool) -> Option<Self> {
        bus_visible.then_some(Self(end))
    }

    /// The witnessed end.
    #[must_use]
    pub fn end(self) -> WireEnd {
        self.0
    }
}

impl Container<Populated> {
    /// Connect two dpni ends while the container is still unplugged — the
    /// populate→connect→bind partial order (cross-dprc-links design D4, extending ADR-0017
    /// decision 3). The face lives on [`Populated`] (residents present, not yet plugged),
    /// beside [`create_resident`](Self::create_resident)/[`assign_in`](Self::assign_in) and
    /// before [`plug`](Self::plug): connect-before-populate (an empty [`Created`] carries no
    /// such method) and a forced bind-then-connect reshape are thus both unrepresentable.
    /// Emits the cross-dprc-links task 3.2 wire vocabulary
    /// ([`WireTransition::connect_wire`]), resolving the issuing ancestor. This types the
    /// ORDER — distinct from [`connect_endpoints`](Self::connect_endpoints), which types the
    /// `0x4` permission gate and stays unchanged.
    ///
    /// Connect-before-populate is unrepresentable: an empty [`Created`] container carries no
    /// connect face, so this does not compile.
    ///
    /// ```compile_fail
    /// use dpaa2_api::families::dprc::{Container, Options};
    /// use dpaa2_api::plan::connect::WireEnd;
    /// use dpaa2_api::core::model::{DpniId, DprcId};
    /// let created = Container::declare().create(Options::DEFAULT);
    /// let a = WireEnd { dpni: DpniId::new(0), container: DprcId::ROOT };
    /// let b = WireEnd { dpni: DpniId::new(1), container: DprcId::ROOT };
    /// // No `connect_wire` on `Container<Created>`: connect-before-populate is unrepresentable.
    /// let _ = created.connect_wire(a, b);
    /// ```
    #[must_use]
    pub fn connect_wire(&self, a: WireEnd, b: WireEnd) -> WireTransition {
        WireTransition::connect_wire(a, b)
    }
}

impl Container<Plugged> {
    /// Connect two already-visible dpni ends after bind — the additionally-legal post-bind
    /// connect (cross-dprc-links design D4): it manufactures no bus device, so it is legal,
    /// but only for ends a scan observed kernel-visible. Both ends are named by a
    /// [`VisibleEndpoint`] witness, so a kernel-invisible end (a post-bind create's
    /// `DeferredVisibility`, cross-dprc-links task 3.4) cannot be named here. Emits the
    /// cross-dprc-links task 3.2 wire vocabulary. The board face records the kernel-end
    /// `ENDPOINT_CHANGED` → `-EPERM`-discarded dmesg law as its expectation
    /// (cross-dprc-links design D4; the group-6 board concern, one sentence here).
    ///
    /// A bare, un-witnessed [`WireEnd`] cannot be named post-bind, so this does not compile.
    ///
    /// ```compile_fail
    /// use dpaa2_api::families::dprc::{Container, Options, ResidentId, ResidentStep};
    /// use dpaa2_api::plan::connect::WireEnd;
    /// use dpaa2_api::core::model::{DpniId, DprcId};
    /// let created = Container::declare().create(Options::DEFAULT);
    /// let populated = match created.create_resident(ResidentId::new(1)) {
    ///     ResidentStep::Placed(c) => c,
    ///     _ => unreachable!(),
    /// };
    /// let plugged = populated.plug();
    /// let a = WireEnd { dpni: DpniId::new(0), container: DprcId::ROOT };
    /// let b = WireEnd { dpni: DpniId::new(1), container: DprcId::ROOT };
    /// // Post-bind connect demands a VisibleEndpoint witness; a bare WireEnd does not type-check.
    /// let _ = plugged.connect_wire(a, b);
    /// ```
    #[must_use]
    pub fn connect_wire(&self, a: VisibleEndpoint, b: VisibleEndpoint) -> WireTransition {
        WireTransition::connect_wire(a.end(), b.end())
    }

    /// Disconnect two already-visible dpni ends after bind — the disconnect-only teardown the
    /// dpni↔dpni kind carries (cross-dprc-links design D3). Same [`VisibleEndpoint`] demand as
    /// [`connect_wire`](Self::connect_wire): an un-observed end cannot be named.
    #[must_use]
    pub fn disconnect_wire(&self, a: VisibleEndpoint, b: VisibleEndpoint) -> WireTransition {
        WireTransition::disconnect_wire(a.end(), b.end())
    }

    /// Create a dpni end into this already-bound container — the SOLE mint of the post-bind
    /// create's eager `DeferredVisibility` obligation and its planned `RebindCycle` discharge,
    /// bundled in a [`PostBindCreate`] (cross-dprc-links design D5; ADR-0017 decision 3; ADR-0022
    /// healing row). As [`VisibleEndpoint::observe`] names the visible-witness constructor, this
    /// names the obligation constructor: the object is MC-accepted but kernel-invisible, so
    /// convergence is judged by re-observation after a scan, never by the create's acceptance.
    /// Both halves mint together, so an obligation-less post-bind create is unrepresentable —
    /// `Container<Plugged>` carries no bare `create_resident`, so this does not compile:
    ///
    /// ```compile_fail
    /// use dpaa2_api::families::dprc::{Container, Options, ResidentId, ResidentStep};
    /// let created = Container::declare().create(Options::DEFAULT);
    /// let populated = match created.create_resident(ResidentId::new(1)) {
    ///     ResidentStep::Placed(c) => c,
    ///     _ => unreachable!(),
    /// };
    /// let plugged = populated.plug();
    /// // No bare `create_resident` on Container<Plugged>: a post-bind create absent its
    /// // DeferredVisibility obligation is unrepresentable (cross-dprc-links design D5).
    /// let _ = plugged.create_resident(ResidentId::new(2));
    /// ```
    #[must_use]
    pub fn create_resident_deferred(&self, endpoint: WireEnd) -> PostBindCreate {
        PostBindCreate::new(endpoint)
    }

    /// Destroy a dpni end in this already-bound container, leaving the lazy stale-node residue
    /// (cross-dprc-links design D5; link-hardening task 2.2): a [`WireResidue::StaleNode`] the
    /// kernel may still list. The model mints this residue only for a bus-visible end
    /// (`models/families/link_lifecycle.qnt` lines 239-253 — destroying a still-populated invisible
    /// end mints none), so the end is named by a [`VisibleEndpoint`] witness, the same demand the
    /// sibling [`connect_wire`](Self::connect_wire) / [`disconnect_wire`](Self::disconnect_wire)
    /// post-bind faces carry. The lazy mirror of
    /// [`create_resident_deferred`](Self::create_resident_deferred) — it blocks no convergence
    /// verdict and demands no discharge, standing indefinitely.
    ///
    /// A bare, un-witnessed [`WireEnd`] cannot name the destroyed end, so this does not compile:
    ///
    /// ```compile_fail
    /// use dpaa2_api::families::dprc::{Container, Options, ResidentId, ResidentStep};
    /// use dpaa2_api::plan::connect::WireEnd;
    /// use dpaa2_api::core::model::{DpniId, DprcId};
    /// let created = Container::declare().create(Options::DEFAULT);
    /// let populated = match created.create_resident(ResidentId::new(1)) {
    ///     ResidentStep::Placed(c) => c,
    ///     _ => unreachable!(),
    /// };
    /// let plugged = populated.plug();
    /// let we = WireEnd { dpni: DpniId::new(3), container: DprcId::ROOT };
    /// // The stale-node mint demands a VisibleEndpoint witness; a bare WireEnd does not type-check.
    /// let _ = plugged.destroy_resident_stale(we);
    /// ```
    #[must_use]
    pub fn destroy_resident_stale(&self, endpoint: VisibleEndpoint) -> WireResidue {
        WireResidue::StaleNode(endpoint.end())
    }
}

impl Container<Emptied> {
    /// `dprc destroy` of an already-emptied container: `Emptied -> Destroyed`
    /// (`dprc_lifecycle.qnt` `destroyContainer` from `Emptied`). No residents remain, so it is
    /// unconditional.
    #[must_use]
    pub fn destroy(self) -> Container<Destroyed> {
        self.into_phase(Destroyed)
    }
}

impl Container<Locked> {
    /// Create a resident under lock: the create class is stripped =>
    /// [`Refusal::TopologyLockGate`] (`0x4`, DPRC-I11 remainder). Enabled-but-refusing
    /// (the phase is unchanged), mirroring the model's `Refused` shape; the lock strip
    /// dominates, so no allocation or duplicate check is reached.
    pub fn create_resident(&self, _id: ResidentId) -> Outcome {
        Outcome::Refused(Refusal::TopologyLockGate)
    }

    /// Assign a resident under lock: the assign class is stripped => `0x4`.
    pub fn assign_in(&self, _id: ResidentId) -> Outcome {
        Outcome::Refused(Refusal::TopologyLockGate)
    }

    /// Spawn under lock: the create class is stripped => `0x4`.
    pub fn spawn_grandchild(&self) -> Outcome {
        Outcome::Refused(Refusal::TopologyLockGate)
    }

    /// `connect` under lock => `0x4` (`dprc_lifecycle.qnt` `connectEndpoints`).
    pub fn connect_endpoints(&self) -> Outcome {
        Outcome::Refused(Refusal::TopologyLockGate)
    }

    /// `assign --plugged` under lock is refused No privilege (`0x4`, V-DPRC-3); the
    /// resident reads back unplugged (unchanged).
    pub fn plug_resident(&self, _id: ResidentId) -> Outcome {
        Outcome::Refused(Refusal::TopologyLockGate)
    }

    /// `assign --plugged=0` under lock => `0x4`.
    pub fn unplug_resident(&self, _id: ResidentId) -> Outcome {
        Outcome::Refused(Refusal::TopologyLockGate)
    }

    /// Move a resident out under lock: the assign class is stripped => `0x4`,
    /// membership unchanged.
    pub fn move_out(&self, _id: ResidentId) -> Outcome {
        Outcome::Refused(Refusal::TopologyLockGate)
    }

    /// `dprc destroy` under lock: the destroy class is stripped => `0x4` (`dprc_lifecycle.qnt`
    /// `destroyContainer`, lock branch). Unlock first to tear down.
    pub fn destroy(&self) -> Outcome {
        Outcome::Refused(Refusal::TopologyLockGate)
    }

    /// `set-locked 0` from the root (`dprc_lifecycle.qnt` `unlock`): restores the unlocked face
    /// — [`Created`] if empty, else [`Populated`]. Always accepted.
    pub fn unlock(self) -> Unlocked {
        if self.residents.is_empty() {
            Unlocked::Empty(self.into_phase(Created))
        } else {
            Unlocked::Occupied(self.into_phase(Populated))
        }
    }
}

impl<S: Active> Container<S> {
    /// `set-label` (`dprc_lifecycle.qnt` `setLabelAt`): accepted in every active phase, [`Locked`]
    /// included — label drift on a locked container is repairable (V-DPRC-3, design
    /// Open Question resolved to its default). The one attribute mutable under lock.
    pub fn set_label(&mut self, label: ConstructName) -> Outcome {
        self.label = label;
        Outcome::Accepted
    }

    /// A Linux bus event on a kernel-active container — a `device_del`, a driver
    /// unbind, or a stray rescan notification (`dprc_lifecycle.qnt` `busRemoveEvent`). DPRC-I7
    /// (Breaking, `docs/baseline/dprc.md` "Kernel-side behavior"): object removal is
    /// Linux-side only — the MC object and its residents survive untouched — so the
    /// event leaves the container unchanged but for the recorded [`Outcome::Accepted`].
    /// No transition maps a bus event to [`Destroyed`]; this method advances nothing,
    /// which is exactly the DPRC-I7 guarantee.
    pub fn bus_remove_event(&self) -> Outcome {
        Outcome::Accepted
    }
}

#[cfg(test)]
mod tests {
    //! Parity of the state sum with `models/families/dprc_lifecycle.qnt` `dprc_lifecycle`, and
    //! the directed lifecycle runs mirrored as typestate walks. The transitions the
    //! reconciler delta requires unrepresentable are witnessed by the `compile_fail`
    //! doctest on [`Container::plug`] rather than a runtime test.

    use super::*;

    // ---- parity: each model sum's Rust copy is complete, both directions ----

    #[test]
    fn container_states_match_the_enum_and_the_model() {
        // dprc_lifecycle.qnt `type ContainerState`: the exact seven cases, in order.
        let sample = [
            ContainerState::Declared,
            ContainerState::Created,
            ContainerState::Populated,
            ContainerState::Plugged(VfioBind::Unbound),
            ContainerState::Locked,
            ContainerState::Emptied,
            ContainerState::Destroyed,
        ];
        // No missing case: every enum variant's name is in the list.
        for s in sample {
            assert!(CONTAINER_STATES.contains(&s.name()), "{}", s.name());
        }
        // No extra case, duplicate-free, exactly the model's seven.
        assert_eq!(CONTAINER_STATES.len(), sample.len());
        let mut seen = CONTAINER_STATES.to_vec();
        seen.sort_unstable();
        seen.dedup();
        assert_eq!(seen.len(), CONTAINER_STATES.len(), "duplicate state name");
    }

    #[test]
    fn typestate_markers_match_the_container_states() {
        // The type-level half of the ADR-0014 tie: each marker's NAME is a state.
        for name in [
            Declared::NAME,
            Created::NAME,
            Populated::NAME,
            Plugged::NAME,
            Locked::NAME,
            Emptied::NAME,
            Destroyed::NAME,
        ] {
            assert!(CONTAINER_STATES.contains(&name), "{name}");
        }
        // And every state has a marker (same count, so the two sets coincide).
        assert_eq!(CONTAINER_STATES.len(), 7);
    }

    #[test]
    fn vfio_bind_variants_match_the_enum() {
        for v in [VfioBind::Unbound, VfioBind::BoundVfioFslMc] {
            assert!(VFIO_BIND_VARIANTS.contains(&v.name()));
        }
        assert_eq!(VFIO_BIND_VARIANTS, ["Unbound", "BoundVfioFslMc"]);
    }

    #[test]
    fn classify_maps_observed_driver_to_bind_state() {
        // design D4/D5 (ADR-0003): the core judges the raw observed driver. Only vfio-fsl-mc is
        // Bound; the default fsl_mc_dprc, a foreign driver, and no driver all read Unbound.
        assert_eq!(
            VfioBind::classify(Some(VFIO_FSL_MC_DRIVER)),
            VfioBind::BoundVfioFslMc
        );
        assert_eq!(
            VfioBind::classify(Some(FSL_MC_DPRC_DRIVER)),
            VfioBind::Unbound
        );
        assert_eq!(
            VfioBind::classify(Some("something_else")),
            VfioBind::Unbound
        );
        assert_eq!(VfioBind::classify(None), VfioBind::Unbound);
    }

    #[test]
    fn classify_maps_observed_residents_to_the_unplugged_faces() {
        // review M2, PASS3-F1: the core owns the Created-vs-Populated rule and restool
        // only observes the two unplugged faces (`dprc_lifecycle.qnt` `unpluggedFace`). An empty
        // child reads Created; a populated one reads Populated over every origin —
        // known or unobservable (PASS3-F2). Both are model states in CONTAINER_STATES.
        let empty: BTreeMap<ObjectRef, ObservedResident> = BTreeMap::new();
        assert_eq!(ContainerState::classify(&empty), ContainerState::Created);
        for origin in [
            Some(ResidentKind::CreatedIn),
            Some(ResidentKind::AssignedIn),
            None,
        ] {
            let populated = BTreeMap::from([(
                ObjectRef::new(crate::core::family::Family::Dpbp, 0),
                ObservedResident {
                    origin,
                    plugged: false,
                },
            )]);
            assert_eq!(
                ContainerState::classify(&populated),
                ContainerState::Populated
            );
        }
        assert!(CONTAINER_STATES.contains(&ContainerState::Created.name()));
        assert!(CONTAINER_STATES.contains(&ContainerState::Populated.name()));
    }

    #[test]
    fn resident_kind_variants_match_the_enum() {
        for k in [ResidentKind::CreatedIn, ResidentKind::AssignedIn] {
            assert!(RESIDENT_KIND_VARIANTS.contains(&k.name()));
        }
        assert_eq!(RESIDENT_KIND_VARIANTS, ["CreatedIn", "AssignedIn"]);
    }

    #[test]
    fn refusal_variants_match_the_enum() {
        for r in [
            Refusal::SpawnViolation,
            Refusal::AllocViolation,
            Refusal::TopologyLockGate,
        ] {
            assert!(REFUSAL_VARIANTS.contains(&r.name()));
        }
        assert_eq!(
            REFUSAL_VARIANTS,
            ["SpawnViolation", "AllocViolation", "TopologyLockGate"]
        );
    }

    #[test]
    fn from_status_is_the_inverse_of_mc_status() {
        // Each refusal round-trips through its byte; the three shapes stay distinct and
        // an unknown status is not collapsed into one of them (design D4; ADR-0003).
        for r in [
            Refusal::SpawnViolation,
            Refusal::AllocViolation,
            Refusal::TopologyLockGate,
        ] {
            assert_eq!(Refusal::from_status(r.mc_status()), Some(r));
        }
        assert_eq!(Refusal::from_status(0x10), None);
    }

    #[test]
    fn outcome_variants_match_the_enum() {
        for o in [
            Outcome::Accepted,
            Outcome::Refused(Refusal::TopologyLockGate),
        ] {
            assert!(OUTCOME_VARIANTS.contains(&o.name()));
        }
        assert_eq!(OUTCOME_VARIANTS, ["Accepted", "Refused"]);
    }

    // ---- helpers ----

    fn created() -> Container<Created> {
        Container::declare().create(Options::DEFAULT)
    }

    fn placed(c: Container<Created>, id: u32, kind: ResidentKind) -> Container<Populated> {
        let step = match kind {
            ResidentKind::CreatedIn => c.create_resident(ResidentId::new(id)),
            ResidentKind::AssignedIn => c.assign_in(ResidentId::new(id)),
        };
        match step {
            ResidentStep::Placed(p) => p,
            _ => panic!("expected the resident to be placed"),
        }
    }

    // ---- directed runs (dprc_lifecycle.qnt) mirrored as typestate walks ----

    #[test]
    fn lifecycle_test() {
        // dprc_lifecycle.qnt `lifecycleTest`: create -> resident -> plug -> bind -> unbind.
        let c = placed(created(), 1, ResidentKind::CreatedIn);
        let mut c = c.plug();
        assert_eq!(c.phase(), ContainerState::Plugged(VfioBind::Unbound));
        assert_eq!(c.bind_vfio(), Outcome::Accepted);
        assert_eq!(c.vfio(), VfioBind::BoundVfioFslMc);
        assert_eq!(c.unbind_vfio(), Outcome::Accepted);
        assert_eq!(c.phase(), ContainerState::Plugged(VfioBind::Unbound));
    }

    #[test]
    fn refusal_statuses_distinct_test() {
        // dprc_lifecycle.qnt `refusalStatusesDistinctTest`: the three statuses are distinct.
        let mut statuses = [
            Refusal::SpawnViolation.mc_status(),
            Refusal::AllocViolation.mc_status(),
            Refusal::TopologyLockGate.mc_status(),
        ];
        statuses.sort_unstable();
        assert_eq!(statuses, [4, 6, 8]);
    }

    #[test]
    fn spawn_refused_0x6_test() {
        // dprc_lifecycle.qnt `spawnRefused0x6Test`: SPAWN absent => 0x6.
        let c = Container::declare().create(Options {
            spawn: false,
            ..Options::DEFAULT
        });
        let out = c.spawn_grandchild();
        assert_eq!(out, Outcome::Refused(Refusal::SpawnViolation));
        assert_eq!(out.mc_status(), 6);
    }

    #[test]
    fn alloc_refused_0x8_test() {
        // dprc_lifecycle.qnt `allocRefused0x8Test`: ALLOC absent => 0x8, nothing created.
        let c = Container::declare().create(Options {
            alloc: false,
            ..Options::DEFAULT
        });
        match c.create_resident(ResidentId::new(1)) {
            ResidentStep::Refused(c, r) => {
                assert_eq!(r, Refusal::AllocViolation);
                assert_eq!(r.mc_status(), 8);
                assert!(c.residents().is_empty());
            }
            _ => panic!("expected an AllocViolation refusal"),
        }
    }

    #[test]
    fn connect_topology_gate_test() {
        // dprc_lifecycle.qnt `connectNoTopologyRefused0x4Test` / `connectWithTopologyTest`.
        let denied = created().connect_endpoints();
        assert_eq!(denied, Outcome::Refused(Refusal::TopologyLockGate));
        assert_eq!(denied.mc_status(), 4);

        let allowed = Container::declare()
            .create(Options {
                topology_changes: true,
                ..Options::DEFAULT
            })
            .connect_endpoints();
        assert_eq!(allowed, Outcome::Accepted);
    }

    #[test]
    fn plugged_move_refused_0x4_test() {
        // dprc_lifecycle.qnt `pluggedMoveRefused0x4Test`: moving a plugged resident => 0x4, stays.
        let mut c = placed(created(), 1, ResidentKind::CreatedIn);
        assert_eq!(c.plug_resident(ResidentId::new(1)), ResidentOp::Done);
        let mut parent = Parent::new();
        let out = c.move_out(ResidentId::new(1), &mut parent);
        assert_eq!(out, ResidentOp::Refused(Refusal::TopologyLockGate));
        assert!(c.residents().contains_key(&ResidentId::new(1)));
        assert!(!parent.contains(ResidentId::new(1)));
    }

    #[test]
    fn eviction_both_kinds_test() {
        // dprc_lifecycle.qnt `evictionBothKindsTest`: non-empty destroy, both resident kinds.
        let c = placed(created(), 1, ResidentKind::CreatedIn);
        let ResidentStep::Placed(c) = c.assign_in(ResidentId::new(2)) else {
            panic!("expected resident 2 assigned in");
        };
        let mut parent = Parent::new();
        let Teardown::Done(c) = c.destroy(&mut parent) else {
            panic!("expected the destroy to complete");
        };
        assert_eq!(c.phase(), ContainerState::Destroyed);
        assert!(c.residents().is_empty());
        // CreatedIn (1) released with the container; AssignedIn (2) re-parented unplugged.
        assert!(!parent.contains(ResidentId::new(1)));
        let re_parented = parent
            .get(ResidentId::new(2))
            .expect("assigned-in returns home");
        assert!(!re_parented.plugged);
    }

    #[test]
    fn dprc_i1_created_resident_never_crosses_the_boundary() {
        // dprc_lifecycle.qnt `DPRC_I1Test`: the CreatedIn resident stays in-container (released),
        // only the AssignedIn resident evicts one hop up.
        let c = placed(created(), 1, ResidentKind::CreatedIn);
        let ResidentStep::Placed(c) = c.assign_in(ResidentId::new(2)) else {
            panic!("expected resident 2 assigned in");
        };
        let mut parent = Parent::new();
        let Teardown::Done(_) = c.destroy(&mut parent) else {
            panic!();
        };
        assert!(!parent.contains(ResidentId::new(1)));
        assert!(parent.contains(ResidentId::new(2)));
    }

    #[test]
    fn child_only_uniqueness_permits_recreate_after_move_out() {
        // The task 1.2 handoff: uniqueness is scoped to THIS container. An id moved out
        // into the parent may be re-created in the child (DPRC-I1 eviction boundary).
        let mut c = placed(created(), 1, ResidentKind::AssignedIn);
        let mut parent = Parent::new();
        assert_eq!(
            c.move_out(ResidentId::new(1), &mut parent),
            ResidentOp::Done
        );
        assert!(parent.contains(ResidentId::new(1)));
        // Re-creating id 1 in the child is permitted (not a global-uniqueness error).
        match c.create_resident(ResidentId::new(1)) {
            ResidentStep::Placed(c) => assert!(c.residents().contains_key(&ResidentId::new(1))),
            _ => panic!("re-creating a moved-out id in the child must be permitted"),
        }
    }

    #[test]
    fn duplicate_id_within_child_is_rejected() {
        let c = placed(created(), 1, ResidentKind::CreatedIn);
        match c.create_resident(ResidentId::new(1)) {
            ResidentStep::Duplicate(_, id) => assert_eq!(id, ResidentId::new(1)),
            _ => panic!("a duplicate id in the same container must be rejected"),
        }
    }

    #[test]
    fn teardown_reachable_test() {
        // dprc_lifecycle.qnt `teardownReachableTest`: empty-first then destroy reaches Destroyed.
        let c = placed(created(), 1, ResidentKind::CreatedIn);
        let ResidentStep::Placed(c) = c.assign_in(ResidentId::new(2)) else {
            panic!("expected resident 2 assigned in");
        };
        let mut parent = Parent::new();
        let Teardown::Done(c) = c.empty(&mut parent) else {
            panic!("expected empty to complete");
        };
        assert_eq!(c.phase(), ContainerState::Emptied);
        let c = c.destroy();
        assert_eq!(c.phase(), ContainerState::Destroyed);
    }

    #[test]
    fn destroy_with_plugged_resident_is_ebusy_not_a_matrix_refusal() {
        // F-ebusy: a still-plugged resident disables destroy (MC -EBUSY), reported as a
        // non-step, never one of the three matrix refusals.
        let mut c = placed(created(), 1, ResidentKind::CreatedIn);
        assert_eq!(c.plug_resident(ResidentId::new(1)), ResidentOp::Done);
        let mut parent = Parent::new();
        match c.destroy(&mut parent) {
            Teardown::ResidentPlugged(c) => {
                assert!(c.residents().contains_key(&ResidentId::new(1)));
            }
            Teardown::Done(_) => panic!("destroy must not proceed with a plugged resident"),
        }
    }

    #[test]
    fn label_under_lock_test() {
        // dprc_lifecycle.qnt `labelUnderLockTest`: set-label accepted on a locked child.
        let c = placed(created(), 1, ResidentKind::CreatedIn);
        let mut c = c.lock();
        let out = c.set_label(ConstructName::from("repaired"));
        assert_eq!(out, Outcome::Accepted);
        assert_eq!(c.phase(), ContainerState::Locked);
        assert_eq!(c.label().as_str(), "repaired");
    }

    #[test]
    fn lock_strips_create_test() {
        // dprc_lifecycle.qnt `lockStripsCreateTest`: create under lock => 0x4.
        let c = placed(created(), 1, ResidentKind::CreatedIn).lock();
        let out = c.create_resident(ResidentId::new(2));
        assert_eq!(out, Outcome::Refused(Refusal::TopologyLockGate));
        assert_eq!(out.mc_status(), 4);
    }

    #[test]
    fn lock_refuses_plug_test() {
        // dprc_lifecycle.qnt `lockRefusesPlugTest`: assign --plugged under lock => 0x4, unplugged.
        let c = placed(created(), 1, ResidentKind::CreatedIn).lock();
        let out = c.plug_resident(ResidentId::new(1));
        assert_eq!(out, Outcome::Refused(Refusal::TopologyLockGate));
        assert_eq!(out.mc_status(), 4);
        assert!(!c.residents()[&ResidentId::new(1)].plugged);
    }

    #[test]
    fn unlock_restores_test() {
        // dprc_lifecycle.qnt `unlockRestoresTest`: unlock restores the create class.
        let c = placed(created(), 1, ResidentKind::CreatedIn).lock();
        let Unlocked::Occupied(c) = c.unlock() else {
            panic!("a populated container unlocks to Populated");
        };
        match c.create_resident(ResidentId::new(2)) {
            ResidentStep::Placed(c) => assert!(c.residents().contains_key(&ResidentId::new(2))),
            _ => panic!("create must be accepted after unlock"),
        }
    }

    #[test]
    fn unlock_of_an_empty_container_restores_created() {
        // dprc_lifecycle.qnt `unlock` residentless branch (dprc-hardening PASS2-F8): the twin of
        // unlock_restores_test's Occupied arm — a residentless lock unlocks to `Created`,
        // the model's `Unlocked::Empty`.
        let Unlocked::Empty(c) = created().lock().unlock() else {
            panic!("a residentless container unlocks to Created");
        };
        assert_eq!(c.phase(), ContainerState::Created);
    }

    #[test]
    fn dprc_i7_bus_event_is_not_an_mc_destroy() {
        // dprc_lifecycle.qnt `DPRC_I7Test`: a bus event leaves a plugged, bound container intact.
        let c = placed(created(), 1, ResidentKind::CreatedIn);
        let mut c = c.plug();
        assert_eq!(c.bind_vfio(), Outcome::Accepted);
        let out = c.bus_remove_event();
        assert_eq!(out, Outcome::Accepted);
        assert_eq!(c.phase(), ContainerState::Plugged(VfioBind::BoundVfioFslMc));
        assert!(c.residents().contains_key(&ResidentId::new(1)));
    }

    #[test]
    fn identity_and_options_are_immutable_across_transitions() {
        // DPRC-I10: identity is pool-assigned once; options never drift off the menu.
        let c = created();
        assert_eq!(c.identity(), POOL_IDENTITY);
        let c = placed(c, 1, ResidentKind::CreatedIn);
        let c = c.lock();
        assert_eq!(c.identity(), POOL_IDENTITY);
        assert_eq!(c.options(), Options::DEFAULT);
    }

    use crate::core::model::{DpniId, DprcId};

    fn wire_end(dpni: u32, container: DprcId) -> WireEnd {
        WireEnd {
            dpni: DpniId::new(dpni),
            container,
        }
    }

    #[test]
    fn fresh_order_populate_connect_then_bind() {
        // Connect lives on the unplugged Populated face, before plug (cross-dprc-links design D4).
        let populated = placed(created(), 1, ResidentKind::CreatedIn);
        let a = wire_end(0, DprcId::ROOT);
        let b = wire_end(1, DprcId::ROOT);
        let wire = populated.connect_wire(a, b);
        assert_eq!(wire, WireTransition::connect_wire(a, b));
        assert!(matches!(
            wire,
            WireTransition::ConnectWire { ancestor, .. } if ancestor == DprcId::ROOT
        ));
        let plugged = populated.plug();
        assert_eq!(plugged.phase(), ContainerState::Plugged(VfioBind::Unbound));
    }

    #[test]
    fn post_bind_connect_of_visible_ends_yields_the_wire_shape() {
        // Post-bind connect/disconnect is legal only for scan-visible ends (cross-dprc-links design D4).
        let plugged = placed(created(), 1, ResidentKind::CreatedIn).plug();
        let a_end = wire_end(0, DprcId::ROOT);
        let b_end = wire_end(1, DprcId::new(2));
        let a = VisibleEndpoint::observe(a_end, true).expect("a visible end mints a witness");
        let b = VisibleEndpoint::observe(b_end, true).expect("a visible end mints a witness");
        assert_eq!(
            plugged.connect_wire(a, b),
            WireTransition::connect_wire(a_end, b_end)
        );
        assert_eq!(
            plugged.disconnect_wire(a, b),
            WireTransition::disconnect_wire(a_end, b_end)
        );
    }

    #[test]
    fn a_kernel_invisible_end_mints_no_visibility_witness() {
        // A kernel-invisible end mints no witness, so it cannot be named post-bind (cross-dprc-links task 3.4).
        let end = wire_end(2, DprcId::ROOT);
        assert_eq!(VisibleEndpoint::observe(end, false), None);
        assert!(VisibleEndpoint::observe(end, true).is_some());
    }

    // ---- post-bind create/destroy healing policy (cross-dprc-links task 3.4; reconciler reqs 4-5) ----

    #[test]
    fn post_bind_create_mints_obligation_and_discharge_on_the_same_end() {
        use crate::plan::Class;
        use crate::plan::connect::discharge;
        // The sole mint bundles the eager obligation and its Disruptive discharge (cross-dprc-links design D5).
        let plugged = placed(created(), 1, ResidentKind::CreatedIn).plug();
        let end = wire_end(2, DprcId::ROOT);
        let create = plugged.create_resident_deferred(end);
        // The discharge leaves the bundle only through the consented gate (link-hardening task 2.1).
        let cycle = discharge(create, Class::Disruptive).expect("a Disruptive allow discharges");
        assert_eq!(create.obligation().endpoint(), end);
        assert_eq!(cycle.endpoint(), end);
        assert_eq!(cycle.class(), Class::Disruptive);
    }

    #[test]
    fn post_bind_destroy_leaves_a_stale_node_that_displays_and_carries_no_discharge() {
        // The lazy mirror: a StaleNode residue that renders and demands no discharge (cross-dprc-links design D5).
        let plugged = placed(created(), 1, ResidentKind::CreatedIn).plug();
        let end = wire_end(3, DprcId::ROOT);
        let witness = VisibleEndpoint::observe(end, true).expect("a visible end mints a witness");
        let residue = plugged.destroy_resident_stale(witness);
        assert_eq!(residue, WireResidue::StaleNode(end));
        assert!(residue.to_string().contains("dpni.3"));
    }
}
