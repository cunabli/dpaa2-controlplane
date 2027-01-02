//! The P3 counted-companion surface for the allocator trio — the Rust twin of the
//! Quint substrate `models/families/pool_lifecycle.qnt` module `pool_lifecycle`
//! (ADR-0019 pattern P3; pool-objects design D1/D2).
//!
//! One generic shape over the family tag ([`PoolFamily`]) plus a runtime
//! [`Ceiling`], instantiated three times for dpbp,
//! dpmcp and dpcon — the model's `const FAMILY` + `const CEILING`, never a params
//! record (the trio's `FamilyParams` are byte-identical, so a params parameter would
//! be dead flexibility; pool-objects design D1). Authored model-first
//! (quint-is-the-spec): the census/sizing types and the convergence predicates are
//! structurally isomorphic to the Quint substrate, and the ADR-0002 §3 law binds them
//! — same counts, same judgments, names converging on readable English. The baseline
//! anchors are `docs/baseline/dpbp.md`, `docs/baseline/dpmcp.md` and
//! `docs/baseline/dpcon.md` (the census-floor refusal DPBP-I7, the never-reset dirty
//! return DPBP-I3/DPMCP-I3/DPCON-I5).
//!
//! # The count→individual boundary sits in the plan (pool-objects design D2)
//!
//! Everything here reasons in counts per (container, family): observed [`PoolCensus`]
//! versus intent-derived requirement ([`derived_requirement`]). No per-object identity
//! type is minted — companions carry no intent-side identity (they wear their
//! consumer's name, ADR-0015) — and no phase/typestate machinery or cross-pattern
//! trait appears (P1/P2 are different patterns by design, ADR-0019). Turning a count
//! delta into concrete create/destroy verbs against concrete ids is the adapter's job
//! (pool-objects design D2); this module speaks only counts and pure judgments.
//!
//! # The one documented shape divergence (ADR-0002 §3)
//!
//! The model expresses convergence as enabled/disabled machine actions
//! (`growEnabled`/`shrinkEnabled`) plus a boolean refusal flag written by
//! `shrinkBelowDrawAt`. This module carries no machine: its named predicates
//! [`PoolCensus::grow_enabled`], [`PoolCensus::shrink_enabled`],
//! [`PoolCensus::converged`] and [`PoolCensus::shrinks_below_draw`] map 1:1 onto
//! `growEnabled`, `shrinkEnabled`, `isConverged` and the `shrinkBelowDrawAt` guard —
//! pure booleans over the census and requirement, not state transitions
//! ([`PoolCensus::converged`] is the FULL `isConverged`: the managed count meets the
//! requirement AND no prune candidate remains, realized at the count level as
//! `foreign_free == 0`). The count-level disposition [`drift_disposition`] emits a
//! [`PoolDeltas`] of create/destroy/prune counts — each field a model action's firing
//! count — or the typed [`ShrinkBelowDraw`] refusal; turning a delta into concrete
//! create/destroy verbs against concrete ids is the adapter's job, and any
//! plan/`Transition` wiring is phase 3's (pool-objects design D2).

use std::collections::BTreeSet;

use crate::core::error::Error;
use crate::core::family::Family;
use crate::core::inventory::{Availability, Ceiling, judge_label};
use crate::core::model::ObjectRef;
use crate::core::types::{ConstructName, raw_capture};
use crate::families::dpio::Priorities;
use crate::intent::compiled::{CompiledPlan, Container};

/// The three pooled families that instantiate the one P3 allocator shape (`pooled:
/// true`; ADR-0019 P3 members minus dpio) — the type-level home of `pooled: true`.
///
/// dpio is deliberately absent: it is `pooled: false` (DPIO-I1), a seat-typed variant,
/// not pool custody, so it has no place in this trio. Its seat-typed surface is a
/// separate deliverable (pool-objects task 2.3), and the absence is witnessed by a
/// `compile_fail`:
///
/// ```compile_fail
/// use dpaa2_api::families::pool_lifecycle::PoolFamily;
/// // dpio is `pooled: false` (DPIO-I1): seat-typed, never pool custody, so it has no
/// // variant in this pooled trio — the seat-typed variant is pool-objects task 2.3.
/// let _ = PoolFamily::Dpio;
/// ```
///
/// The family→pattern table lint that keeps this trio honest against `FamilyParams` is
/// carried by bead dpaa2-controlplane-qtk (ADR-0014's named-bead form; the trio here is
/// a linted copy of the P3 `pooled: true` rows).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum PoolFamily {
    /// Buffer pool (`dpbp.N`) — `FSL_MC_POOL_DPBP`.
    Dpbp,
    /// MC command portal (`dpmcp.N`) — `FSL_MC_POOL_DPMCP`.
    Dpmcp,
    /// Concentrator (`dpcon.N`) — `FSL_MC_POOL_DPCON`.
    Dpcon,
}

/// The [`PoolFamily`] variant names, in declaration order — the Rust copy of the three
/// `pooled: true` P3 rows (ADR-0014: an enumeration that restates the model is a linted
/// copy, kept honest by the exhaustive `match` in [`PoolFamily::name`]).
pub const POOL_FAMILY_VARIANTS: [&str; 3] = ["Dpbp", "Dpmcp", "Dpcon"];

impl PoolFamily {
    /// The whole pooled trio — the Rust copy of the P3 `pooled: true` member set (dpbp,
    /// dpmcp, dpcon; ADR-0019). A family outside this array has no variant, so the
    /// unpooled dpio is unrepresentable here by construct.
    pub const POOL_FAMILIES: [Self; 3] = [Self::Dpbp, Self::Dpmcp, Self::Dpcon];

    /// This variant's name, the token [`POOL_FAMILY_VARIANTS`] lists (ADR-0014).
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Dpbp => "Dpbp",
            Self::Dpmcp => "Dpmcp",
            Self::Dpcon => "Dpcon",
        }
    }

    /// The corpus-wide [`Family`] this pooled tag denotes — the bridge to the plan key
    /// and inventory, whose domains range over the full sixteen (`core::family`).
    #[must_use]
    pub const fn family(self) -> Family {
        match self {
            Self::Dpbp => Family::Dpbp,
            Self::Dpmcp => Family::Dpmcp,
            Self::Dpcon => Family::Dpcon,
        }
    }
}

/// Custody scope — whether a (container, family) pair is judged at the Linux root or inside a
/// child container. The Rust twin of the model's `CustodyScope` sum, carried as data in `Conv`
/// (ADR-0002 §3; ADR-0020, design D10 amendment): root capacity is grow-only (every plugged
/// object is `fsl_mc_allocator`-bound with no safe drawn-ness signal), a child runs the
/// unplug-probe reclaim law unchanged. Threaded as a parameter into [`drift_disposition`],
/// never a global.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CustodyScope {
    /// The Linux root container: grow-only at runtime (ADR-0020 decisions 1/3). A managed
    /// surplus is the [`PoolDisposition::RebootRequired`] residue, never a destroy, and prune
    /// reaches only the never-plugged foreign (decision 4).
    RootScope,
    /// A child container: VFIO owns the residents, no allocator competes, so the unplug-probe
    /// reclaim and the [`ShrinkBelowDraw`] refusal fire (ADR-0020 decision 3).
    ChildScope,
}

/// The observed-vs-required surplus a grow-only root pool family reports when its managed
/// count sits ABOVE the derived requirement — the Rust twin of the model's `PoolResidue`
/// record (`{ family, observed, required }`; ADR-0020, design D10 amendment). Root capacity
/// cannot be reclaimed at runtime (ADR-0020 decisions 1/3), so a surplus is reported and the
/// reboot named as the reconciliation path — one instance of the grow-only dpio
/// [`SeatResidue`](crate::families::dpio::SeatResidue), never a runtime destroy.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PoolResidue {
    /// The family whose observed managed count exceeds the required one.
    pub family: PoolFamily,
    /// The observed managed count (the model's `managedCount`).
    pub observed: i64,
    /// The required managed count the observed count sits above (the derivation target).
    pub required: i64,
}

impl core::fmt::Display for PoolResidue {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(
            f,
            "{} pool: observed {} exceed the required {}; root capacity only grows, so the \
             surplus stays until a reboot restores the boot-time layout",
            self.family.name(),
            self.observed,
            self.required,
        )
    }
}

/// The grow-only root pool disposition — the Rust twin of the model's `PoolDisposition` sum
/// (`Converged | RebootRequired(PoolResidue)`; ADR-0020, design D10 amendment). A family at or
/// below its requirement is [`Self::Converged`] (a deficit is the grow's concern, not this
/// sum's); above it, the surplus is a typed [`Self::RebootRequired`] residue, never a
/// torn-down object — mirroring the dpio [`SeatDisposition`](crate::families::dpio::SeatDisposition).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PoolDisposition {
    /// The observed managed count meets the requirement (grow-only, so equal or a deficit the
    /// grow tops up).
    Converged,
    /// The observed managed count exceeds the requirement: the typed reboot-required residue.
    RebootRequired(PoolResidue),
}

/// The grow-only root pool disposition for one family — the model's `poolDisposition`
/// (`if managedCount <= derivedReq Converged else RebootRequired`; ADR-0020, design D10
/// amendment). A surplus at root is reported, never reclaimed: the runtime teardown ADR-0020
/// forbids has no verb to reach, so the reconciliation path is a reboot.
///
/// Pure and sans-io: it compares the observed managed count the caller supplies against the
/// derived requirement, observing and driving nothing — the seat twin of
/// [`seat_disposition`](crate::families::dpio::seat_disposition).
#[must_use]
pub const fn pool_disposition(family: PoolFamily, observed: i64, required: i64) -> PoolDisposition {
    if observed <= required {
        PoolDisposition::Converged
    } else {
        PoolDisposition::RebootRequired(PoolResidue {
            family,
            observed,
            required,
        })
    }
}

/// The observed census of one (container, pool-family) pair — plain count data the
/// adapter feeds in phase 3, mirroring the model's count vocabulary (`pool_lifecycle`
/// `poolPopulation`/`freePool`/draw/`born`; ADR-0011).
///
/// `population` is the model's `poolPopulation` (every member of the family parented to
/// the container, the census the ceiling gate judges); `free` and `drawn` split it by
/// custody (an undrawn member sits in the free pool, a drawn one is claimed by a
/// consumer) — `drawn` is the real draw facet, never the plugged proxy the old census used
/// (pool-objects design D10); `born` is the DPL-born, free, structurally prune-exempt count
/// (the model anchor `born`, seeded free — a boot-baseline object is foreign, roadmap #14);
/// `foreign_free` is the free count whose label names neither a declared consumer nor the
/// DPL — undeclared capacity the prune reclaims; `born_drawn` is the DPL-born count a
/// consumer genuinely draws (the environment-adversary case, V-POOL-6), netted out of the
/// draw guard so the DPL-born pool never masquerades as a live consumer blocking a managed
/// grow (pool-objects design D3: DPL-born stays untouched).
///
/// The label judgment is the count-level realization of the model's `managed` ghost set.
/// The model tracks each companion the reconciler grew in a `Set[ObjId]`; the count level
/// cannot, so declaredness is judged by label: a reconciler-created companion wears its
/// consumer's name (ADR-0015), [`judge_label`](crate::core::inventory)'s `"dpl"` sentinel
/// marks the DPL-born, and anything else is foreign — the same label-fingerprint
/// declaredness the [`plan::dprc`](crate::plan::dprc) `PruneBucket` decides prune candidacy
/// with. So the free pool splits three ways — `born`, `foreign_free`, and the reconciler's
/// own free managed — and `managed = population - born - foreign_free - born_drawn -
/// foreign_drawn` counts only the reconciler's companions (the model's `managedCount`), drawn
/// ones included, with BOTH DPL-born subsets (free `born` and drawn `born_drawn`) and BOTH
/// foreign subsets (free `foreign_free` and drawn `foreign_drawn`) netted out. A *drawn*
/// foreign individual is its own census facet, `foreign_drawn`, not a managed one: it nets out
/// of `managed` so it never masks a grow deficit at count level (bead
/// dpaa2-controlplane-960.21; pool-objects design D2 conservative bias retired at the count
/// level). A *drawn* DPL-born is likewise NOT counted — it is judged (empty label ⇒ DPL
/// sentinel) and netted into `born_drawn`, so the model's `drawnManaged` guard base is
/// `drawn - born_drawn` (V-POOL-6; pool-objects design D3).
///
/// The invariant arithmetic (`free + drawn == population`, `0 <= born + foreign_free <= free`,
/// `0 <= born_drawn <= drawn`, `0 <= born_drawn + foreign_drawn <= drawn`) is a debug assertion
/// in [`PoolCensus::new`]/[`PoolCensus::with_foreign_drawn`]: the adapter is the
/// trust boundary counting its own observation, so a violated invariant is a miscount to catch
/// in test/debug, not untrusted input to reject at runtime.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PoolCensus {
    population: i64,
    free: i64,
    drawn: i64,
    born: i64,
    foreign_free: i64,
    born_drawn: i64,
    /// The plugged subset of `foreign_free` — allocator-bound residue excluded from the ROOT
    /// prune count (ADR-0020 decision 4; the model's `prunable` gate `scope == ChildScope or
    /// not(plugged)`). Defaults to 0 via `new`; `census_of` sets it from the plugged facet.
    foreign_free_plugged: i64,
    /// The plugged rows wearing any non-empty label — the runtime-created capacity the root
    /// residue reports (ADR-0020 decision 2). A non-empty label proves runtime creation whether
    /// or not the label is currently declared; an empty label is the DPL boot sentinel, exempt.
    /// Defaults to 0 via `new`; `census_of` sets it.
    labeled_plugged: i64,
    /// The drawn foreign subset — an undeclared object a consumer draws, its own facet rather
    /// than a managed one (bead dpaa2-controlplane-960.21). It nets out of [`managed`](Self::managed)
    /// so a drawn foreign never masks a grow deficit at count level. Defaults to 0 via `new`
    /// (and reads 0 under the restool shim, which never observes the draw); `census_of` sets it.
    foreign_drawn: i64,
}

impl PoolCensus {
    /// Builds a census from an observation. `population` is every plugged member of the
    /// family in the container, split into `free` (undrawn, in the pool) and `drawn`
    /// (claimed by a consumer); `born` is the free DPL-born, prune-exempt subset; `born_drawn`
    /// is the DPL-born subset a consumer genuinely draws (V-POOL-6), netted out of the guard.
    ///
    /// The custody split (`free + drawn == population`), the free subsets
    /// (`0 <= born + foreign_free <= free`) and the drawn DPL-born subset
    /// (`0 <= born_drawn <= drawn`) are debug-asserted — a miscount is an adapter bug, not a
    /// runtime condition (see the type-level note).
    #[must_use]
    pub fn new(
        population: i64,
        free: i64,
        drawn: i64,
        born: i64,
        foreign_free: i64,
        born_drawn: i64,
    ) -> Self {
        debug_assert!(
            population >= 0
                && free >= 0
                && drawn >= 0
                && born >= 0
                && foreign_free >= 0
                && born_drawn >= 0,
            "census counts are non-negative"
        );
        debug_assert!(
            free + drawn == population,
            "custody split: free + drawn == population"
        );
        debug_assert!(
            born + foreign_free <= free,
            "the born and foreign-free subsets are free and disjoint (born + foreign_free <= free); a drawn one folds into drawn"
        );
        debug_assert!(
            born_drawn <= drawn,
            "the drawn DPL-born subset is drawn (born_drawn <= drawn)"
        );
        Self {
            population,
            free,
            drawn,
            born,
            foreign_free,
            born_drawn,
            foreign_free_plugged: 0,
            labeled_plugged: 0,
            foreign_drawn: 0,
        }
    }

    /// Records the plugged subset of `foreign_free` — the `fsl_mc_allocator`-bound residue root
    /// prune must not reach (ADR-0020 decision 4). The producer boundary [`census_of`] sets it
    /// from the observed plugged facet; the count is within `foreign_free` (debug-asserted, an
    /// adapter miscount).
    #[must_use]
    pub fn with_foreign_free_plugged(mut self, n: i64) -> Self {
        debug_assert!(
            n >= 0 && n <= self.foreign_free,
            "the plugged foreign-free subset is within foreign_free (0 <= foreign_free_plugged <= foreign_free)"
        );
        self.foreign_free_plugged = n;
        self
    }

    /// Records the drawn foreign subset — an undeclared object a consumer draws (bead
    /// dpaa2-controlplane-960.21). The producer boundary [`census_of`] sets it from the drawn
    /// facet; the drawn subsets are disjoint and within `drawn` (`born_drawn + foreign_drawn <=
    /// drawn`, debug-asserted, an adapter miscount).
    #[must_use]
    pub fn with_foreign_drawn(mut self, n: i64) -> Self {
        debug_assert!(
            n >= 0 && self.born_drawn + n <= self.drawn,
            "the drawn foreign and DPL-born subsets are disjoint and drawn (born_drawn + foreign_drawn <= drawn)"
        );
        self.foreign_drawn = n;
        self
    }

    /// Records the plugged rows wearing any non-empty label — the observed count the root residue
    /// reports (ADR-0020 decision 2). The producer boundary [`census_of`] sets it; the count is
    /// within the population (debug-asserted, an adapter miscount).
    #[must_use]
    pub fn with_labeled_plugged(mut self, n: i64) -> Self {
        debug_assert!(
            n >= 0 && n <= self.population,
            "the labeled-plugged subset is within the population (0 <= labeled_plugged <= population)"
        );
        self.labeled_plugged = n;
        self
    }

    /// The total plugged population (the model's `poolPopulation`) — the census the
    /// ceiling gate judges (ADR-0011).
    #[must_use]
    pub const fn population(self) -> i64 {
        self.population
    }

    /// The free-pool count (undrawn members).
    #[must_use]
    pub const fn free(self) -> i64 {
        self.free
    }

    /// The total drawn count (every member a consumer draws) — the accounting half of
    /// `free + drawn == population`. The model's `drawnManaged` guard base nets the drawn
    /// DPL-born out of this: see [`PoolCensus::drawn_managed`].
    #[must_use]
    pub const fn drawn(self) -> i64 {
        self.drawn
    }

    /// The drawn count a consumer genuinely holds against the DPL-born (the V-POOL-6
    /// environment-adversary draw) — netted out of the draw guard so the DPL-born never
    /// reads as a live consumer.
    #[must_use]
    pub const fn born_drawn(self) -> i64 {
        self.born_drawn
    }

    /// The drawn foreign subset — an undeclared object a consumer draws, netted out of
    /// [`managed`](Self::managed) as its own facet (bead dpaa2-controlplane-960.21). Zero unless
    /// [`census_of`] set it (and zero under the restool shim, which never reads the draw).
    #[must_use]
    pub const fn foreign_drawn(self) -> i64 {
        self.foreign_drawn
    }

    /// The drawn count that counts toward the draw guard — the model's `drawnManaged`
    /// (`drawn - born_drawn`). A drawn foreign still counts here (conservative, biasing to the
    /// refusal); a drawn DPL-born does not (it is the board's boot pool, not a live consumer;
    /// V-POOL-6).
    #[must_use]
    pub const fn drawn_managed(self) -> i64 {
        // Retained conservatism: this guard base keeps counting a drawn foreign, unlike managed() (bead dpaa2-controlplane-960.21).
        self.drawn - self.born_drawn
    }

    /// The free DPL-born, prune-exempt count (the model anchor `born`; roadmap #14).
    #[must_use]
    pub const fn born(self) -> i64 {
        self.born
    }

    /// The free, undeclared, non-DPL-born count — the count-level realization of the
    /// model's prune target set (`prunable`; pool-objects design D3). It is the prune
    /// emission of [`drift_disposition`] and, when non-zero, the reason a census is not
    /// converged even at the managed requirement.
    #[must_use]
    pub const fn foreign_free(self) -> i64 {
        self.foreign_free
    }

    /// The plugged subset of the foreign-free — at root scope an `fsl_mc_allocator`-bound
    /// residue prune must not reach (ADR-0020 decision 4). Zero unless [`census_of`] recorded
    /// it from the observed plugged facet.
    #[must_use]
    pub const fn foreign_free_plugged(self) -> i64 {
        self.foreign_free_plugged
    }

    /// The plugged count wearing any non-empty label — the root residue's observed count
    /// (ADR-0020 decision 2). A non-empty label proves runtime creation whether or not the label
    /// is currently declared, so this fires at an empty intent where `managed` reads zero; the
    /// empty-label DPL boot pool is exempt. Zero unless [`census_of`] set it.
    #[must_use]
    pub const fn labeled_plugged(self) -> i64 {
        self.labeled_plugged
    }

    /// The never-plugged foreign-free count — the root prune target (ADR-0020 decision 4: a
    /// never-plugged undeclared object carries no allocator binding, so prune reaches it). The
    /// count-level realization of the model's `prunable` gate `scope == ChildScope or
    /// not(plugged)` at root scope; at child scope prune uses the whole `foreign_free`.
    #[must_use]
    pub const fn foreign_free_unplugged(self) -> i64 {
        self.foreign_free - self.foreign_free_plugged
    }

    /// The reconciler-owned count — the model's `managedCount`: the population minus both
    /// DPL-born subsets (free `born` and drawn `born_drawn`) and both foreign subsets (free
    /// `foreign_free` and drawn `foreign_drawn`), so neither the boot pool nor an out-of-band
    /// create ever counts toward the requirement.
    ///
    /// With the drawn-foreign facet observed this IS the model's `managedCount` exactly: a drawn
    /// foreign nets out here, so it no longer masks a grow deficit (bead
    /// dpaa2-controlplane-960.21; pool-objects design D2 conservative bias retired at the count
    /// level). Under the restool shim the facet reads 0 and the old fold is vacuous. This
    /// intentionally reaches [`grow_enabled`](Self::grow_enabled),
    /// [`shrink_enabled`](Self::shrink_enabled), [`pool_disposition`], and the converged
    /// judgment — all of whose model twins read the ghost `managedCount`.
    #[must_use]
    pub const fn managed(self) -> i64 {
        self.population - self.born - self.foreign_free - self.born_drawn - self.foreign_drawn
    }

    /// The free reconciler-owned count — the free pool minus the free DPL-born and the
    /// undeclared foreign-free, so neither the prune-exempt boot object nor a prune
    /// candidate is ever a shrink victim (the model's "a free *managed* individual exists"
    /// in `shrinkEnabled`; pool-objects design D3).
    #[must_use]
    pub const fn managed_free(self) -> i64 {
        self.free - self.born - self.foreign_free
    }

    /// Whether a create is admitted against the ceiling — the model's `censusAdmitsCreate`
    /// (`poolPopulation < CEILING`; DPBP-I7, ADR-0011). The refusal is a disabled create,
    /// never a recorded over-ceiling state.
    ///
    /// The two measured variants carry different arithmetic because they measure different
    /// things (bead dpaa2-controlplane-b4c):
    /// - [`Ceiling::Counted`] is a **live free count** (dpbp's `bp` pool row, ADR-0011
    ///   decision 1) — the remaining headroom itself, which shrinks as objects exist. A
    ///   create admits while any unit is free: `n > 0`, at any population (the V-CEIL-1 law —
    ///   the board refuses a dpbp create exactly at zero free). Population is NOT compared to
    ///   it: on an aged board population can exceed the free count while units remain.
    /// - [`Ceiling::Observed`] is a **static bracket** (dpmcp per-boot budget, dpni 18) the
    ///   population grows into: a create admits while `population < n`.
    ///
    /// [`Ceiling::Unknown`] has no model counterpart (the model's `CEILING` is always an
    /// int). This follows the intent-layer posture for an unknown ceiling: admit and
    /// warn, never refuse ([`Warning::UnknownCeiling`](crate::intent::refuse) in
    /// `intent::refuse`), so an unmeasured pool does not block convergence.
    #[must_use]
    pub fn admits_create(self, ceiling: &Ceiling) -> bool {
        match ceiling {
            Ceiling::Counted(n) => *n > 0,
            Ceiling::Observed { n, .. } => self.population < *n,
            Ceiling::Unknown => true,
        }
    }

    /// Grow is enabled at a deficit that the ceiling admits — the model's `growEnabled`
    /// (`managedCount < derivedReq and censusAdmitsCreate`).
    #[must_use]
    pub fn grow_enabled(self, requirement: i64, ceiling: &Ceiling) -> bool {
        self.managed() < requirement && self.admits_create(ceiling)
    }

    /// Shrink is enabled at a surplus with a free reconciler-owned individual to
    /// destroy — the model's `shrinkEnabled` (`managedCount > derivedReq and` a free
    /// managed exists). Free-only: the drawn population and the
    /// prune-exempt born are never candidates (pool-objects design D3).
    #[must_use]
    pub fn shrink_enabled(self, requirement: i64) -> bool {
        self.managed() > requirement && self.managed_free() > 0
    }

    /// Converged in full — the model's `isConverged` (`managedCount == derivedReq and
    /// not(anyPrunable)`): the reconciler-owned count meets the
    /// requirement AND no prune candidate remains. The prune half is realized at the count
    /// level as `foreign_free == 0`, since a foreign-free member is exactly a `prunable`
    /// one (undeclared, non-DPL-born, free; pool-objects design D3). A converged census is
    /// the idempotence witness: [`drift_disposition`] emits an empty [`PoolDeltas`] over it.
    ///
    /// This is the CHILD-scope realization of `isConverged` (child prune reaches every
    /// foreign-free member, so full convergence needs `foreign_free == 0`). At root scope a
    /// managed surplus is grow-only residue and a plugged foreign is retained (ADR-0020), so
    /// the root prune-clear is [`foreign_free_unplugged`](Self::foreign_free_unplugged) `== 0`
    /// and a surplus renders as [`pool_disposition`], never a false non-convergence.
    #[must_use]
    pub fn converged(self, requirement: i64) -> bool {
        self.managed() == requirement && self.foreign_free == 0
    }

    /// Whether the requirement has fallen below the managed drawn count — the refusal
    /// precondition a free-only shrink cannot meet (the model's `shrinkBelowDrawAt`
    /// guard `derivedReq < drawnManaged`; pool-objects design D3). The DPL-born boot pool is
    /// netted out ([`drawn_managed`](Self::drawn_managed)), so a plugged DPL-born pool never
    /// forces this refusal (V-POOL-6). A requirement below draw surfaces to the operator, never
    /// a teardown of a live consumer; emitting the typed refusal is the disposition's
    /// (pool-objects task 2.2).
    #[must_use]
    pub fn shrinks_below_draw(self, requirement: i64) -> bool {
        requirement < self.drawn_managed()
    }
}

/// The intent-derived requirement for one (container, pool-family) pair — the count of
/// planned companions of `family` in `container`, consumed unchanged from the compiled
/// plan (ADR-0012 counts; the `derive_consumer_containers` filter idiom,
/// `plan::dprc`). The count→requirement is a plain population of the plan, never a
/// re-derivation; the sizing rules already ran in the intent compiler.
#[must_use]
pub fn derived_requirement(plan: &CompiledPlan, container: &Container, family: PoolFamily) -> i64 {
    let fam = family.family();
    i64::try_from(
        plan.objects
            .iter()
            .filter(|o| o.container() == container && o.key().family == fam)
            .count(),
    )
    .unwrap_or(i64::MAX)
}

/// The typed refusal a requirement below the drawn count raises — the Rust twin of the
/// model's observable `refusal` flag written by `shrinkBelowDrawAt`
/// (pool-objects design D3). A free-only shrink cannot reach a live consumer, so a
/// requirement under the drawn count surfaces to the operator by name and count, never a
/// forced teardown; [`drift_disposition`] returns it in place of any deltas.
///
/// Namespaced like the `plan::dprc` prune refusals (no `lib.rs` re-export — a P3 refusal
/// is a family concern, not a corpus-wide one). It folds into the crate error idiom via
/// [`From`] ⇒ [`Error::ShrinkBelowDraw`], the [`DeadOptionRefusal`] idiom.
///
/// [`DeadOptionRefusal`]: crate::families::dpni::DeadOptionRefusal
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[must_use]
pub struct ShrinkBelowDraw {
    /// The family whose requirement fell below its draw.
    pub family: PoolFamily,
    /// The derived requirement (the model's `derivedReq`).
    pub requirement: i64,
    /// The managed drawn count the requirement fell below (the model's `drawnManaged`; a drawn
    /// foreign folds in, biasing conservative, but the DPL-born boot pool is netted out — see
    /// [`drift_disposition`] and [`PoolCensus::drawn_managed`]).
    pub drawn: i64,
}

impl core::fmt::Display for ShrinkBelowDraw {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(
            f,
            "{} requirement {} is below the drawn count {}: a free-only shrink cannot reach a live consumer",
            self.family.name(),
            self.requirement,
            self.drawn
        )
    }
}

impl From<ShrinkBelowDraw> for Error {
    /// A shrink-below-draw refusal is a configuration boundary error — the crate error
    /// idiom (the sibling of the dpni [`DeadOptionRefusal`]'s [`Error::Config`]).
    ///
    /// [`DeadOptionRefusal`]: crate::families::dpni::DeadOptionRefusal
    fn from(refusal: ShrinkBelowDraw) -> Self {
        Error::ShrinkBelowDraw(refusal)
    }
}

/// The count-level convergence emission for one (container, pool-family) pair — the Rust
/// twin of the model's three disposition actions, each field the count of one action's
/// firings needed to reach the derived requirement (pool-objects task 2.2; pool-objects design D2/D3).
///
/// Each field maps 1:1 onto a model action: `create` ↔ `growCreateAt`, `destroy` ↔
/// `shrinkDestroyAt` (free managed only), `prune` ↔ `pruneAt`
/// (undeclared ∧ non-DPL-born ∧ free); an empty deltas ([`is_empty`](Self::is_empty))
/// ↔ `isConverged`, the idempotence witness. All three counts are non-negative.
///
/// Grow and prune can co-occur — a deficit standing alongside foreign free objects — so the
/// emission is a struct of counts, not a single-verdict enum: one pass both grows toward the
/// requirement and reclaims the undeclared.
///
/// # The count→individual boundary is the dispatch edge (pool-objects design D2)
///
/// These deltas speak only counts; the adapter resolves a delta to concrete ids. A `create`
/// mints that many companions wearing the consumer's name (ADR-0015). A `destroy` or `prune`
/// takes its victims from the *free* set only, selected arbitrarily — anonymity is the
/// pattern's truth, so which free individual goes is not a policy surface (pool-objects design D2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[must_use]
pub struct PoolDeltas {
    /// Creates for a deficit — the model's `growCreateAt` firing count, ceiling-capped.
    pub create: i64,
    /// Destroys of free managed individuals for a surplus — the model's `shrinkDestroyAt`
    /// firing count (a drawn individual is never a victim).
    pub destroy: i64,
    /// Prunes of undeclared, non-DPL-born, free objects — the model's `pruneAt` firing
    /// count (the census `foreign_free`).
    pub prune: i64,
}

impl PoolDeltas {
    /// Whether the pass emits nothing — the model's `isConverged`, and the idempotence
    /// witness: a converged census yields an empty deltas, and a second pass over it does
    /// too.
    #[must_use]
    pub const fn is_empty(self) -> bool {
        self.create == 0 && self.destroy == 0 && self.prune == 0
    }
}

/// Decides the count-level convergence for one (container, pool-family) pair — the Rust
/// twin of the model's disposition actions `growCreateAt`/`shrinkDestroyAt`/`pruneAt`/
/// `shrinkBelowDrawAt` (`pool_lifecycle`; pool-objects design D3). Pure and total: it
/// observes nothing and drives nothing — the caller supplies the census, the derived
/// requirement, and the family ceiling.
///
/// A requirement below the drawn count is the one refusal: a free-only shrink cannot reach
/// a live consumer, so it returns [`ShrinkBelowDraw`] and emits no deltas (spec "emits no
/// destroy"; the model guard `derivedReq < drawnManaged`). The census `drawn` may include a
/// drawn foreign individual — count-indistinguishable from a drawn managed one — which
/// biases toward the refusal, never toward a teardown; that is the conservative direction
/// (pool-objects design D2).
///
/// Otherwise it emits [`PoolDeltas`]:
/// - `create` = the deficit (`requirement - managed`, floored at 0) capped by the ceiling
///   headroom: the live free count `n` directly for [`Ceiling::Counted`] (the free units ARE
///   the headroom; bead dpaa2-controlplane-b4c), the static bracket `n - population` for
///   [`Ceiling::Observed`], unbounded for [`Ceiling::Unknown`] (the admit-and-warn posture). A
///   ceiling-capped grow converges the remainder on a later pass (level-triggered).
/// - `destroy` = the surplus (`managed - requirement`, floored at 0) capped by the free
///   managed count — free individuals only, the drawn ones are never candidates and a
///   surplus beyond the free count waits for returns.
/// - `prune` = the census `foreign_free` (undeclared ∧ non-DPL-born ∧ free); the born are
///   structurally exempt because they are not counted foreign.
///
/// Grow and prune co-occur when a deficit stands alongside foreign objects — that is why the
/// emission is a deltas struct, not a single verdict.
///
/// # Custody scope narrows the shrink at root (ADR-0020, design D10 amendment)
///
/// At [`CustodyScope::ChildScope`] the disposition is as above — the unplug-probe reclaim law
/// (ADR-0020 decision 3). At [`CustodyScope::RootScope`] root capacity is grow-only: every
/// plugged object is `fsl_mc_allocator`-bound with no safe drawn-ness signal, so
/// - it never returns [`ShrinkBelowDraw`] (root drawn-ness is unobservable — a surplus is the
///   [`pool_disposition`] residue, not a refusal);
/// - `destroy` is always 0 (a managed surplus is the reboot-required residue, decision 2);
/// - `prune` is the never-plugged foreign-free count only
///   ([`PoolCensus::foreign_free_unplugged`]) — a plugged foreign is allocator-bound residue
///   (decision 4).
///
/// `create` (the grow) is identical at either scope: root sizes to intent by growing.
///
/// # Errors
/// At [`CustodyScope::ChildScope`], returns [`ShrinkBelowDraw`] when `requirement` falls below
/// the census drawn count — a free-only shrink cannot reach a live consumer, so the shortage
/// surfaces to the operator rather than tearing one down. No deltas accompany the refusal.
/// [`CustodyScope::RootScope`] never returns it.
pub fn drift_disposition(
    family: PoolFamily,
    census: PoolCensus,
    requirement: i64,
    ceiling: &Ceiling,
    scope: CustodyScope,
) -> Result<PoolDeltas, ShrinkBelowDraw> {
    // Below-draw refusal is child-scoped: root drawn-ness is unobservable (ADR-0020 decision 3; `shrinkBelowDrawAt` guard).
    if scope == CustodyScope::ChildScope && census.shrinks_below_draw(requirement) {
        return Err(ShrinkBelowDraw {
            family,
            requirement,
            drawn: census.drawn_managed(),
        });
    }
    let deficit = (requirement - census.managed()).max(0);
    let create = match ceiling {
        // Counted is the live free count: it is the headroom directly (bead dpaa2-controlplane-b4c).
        Ceiling::Counted(n) => deficit.min((*n).max(0)),
        // Observed is a static bracket: headroom is the bracket minus the population.
        Ceiling::Observed { n, .. } => deficit.min((n - census.population()).max(0)),
        Ceiling::Unknown => deficit,
    };
    let (destroy, prune) = match scope {
        CustodyScope::ChildScope => (
            (census.managed() - requirement)
                .max(0)
                .min(census.managed_free()),
            census.foreign_free(),
        ),
        // Root grow-only: no managed-surplus destroy (it is the `pool_disposition` residue), prune only never-plugged (ADR-0020).
        CustodyScope::RootScope => (0, census.foreign_free_unplugged()),
    };
    Ok(PoolDeltas {
        create,
        destroy,
        prune,
    })
}

// ---- the observation surface: raw rows in, a pure census out (pool-objects design D2/D3) ----

raw_capture! {
    /// The MC label column of a pool row, captured verbatim — any content is valid, the empty
    /// string included (the empty column is the DPL sentinel
    /// [`judge_label`](crate::core::inventory) reads as `"dpl"`).
    ///
    /// Deliberately NOT a [`ConstructName`]: a raw label is an *observation to be judged*, not
    /// a declared name to be reified — its invariant is verbatim capture, and it is judged
    /// through [`judge_label`](crate::core::inventory) (via
    /// [`ObservedPoolObject::membership`]), never validated or namespaced. Minted through the
    /// shared [`raw_capture!`](crate::core::types) capture contract it shares with
    /// [`RawDriver`].
    RawLabel
}

impl RawLabel {
    /// Whether the label column was empty — the DPL sentinel's shape. Family-specific, not
    /// part of the shared capture contract, so it stays a hand impl.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

raw_capture! {
    /// A sysfs driver-link basename bound to a device, captured verbatim — the kernel-face
    /// capture, colocated with [`RawLabel`] as the two `raw_capture!` mints; its judges live
    /// in `core::model`.
    ///
    /// Deliberately NOT a [`ConstructName`]: a bound driver is
    /// an *observation to be judged*, not a declared name to be reified — its invariant is
    /// verbatim capture. Presence is consulted by
    /// [`judge_bind_probe`](crate::core::model::judge_bind_probe) (a bound driver plus a netdev
    /// is [`BindProbe::Live`](crate::core::model::BindProbe::Live)); content is compared by
    /// [`VfioBind::classify`](crate::families::dprc::VfioBind::classify) against
    /// [`VFIO_FSL_MC_DRIVER`](crate::families::dprc::VFIO_FSL_MC_DRIVER). It validates nothing at
    /// construction — absence is `None` at the contract, so there is no empty-sentinel role — and
    /// is never namespaced. Minted through the shared [`raw_capture!`](crate::core::types)
    /// capture contract it shares with [`RawLabel`].
    RawDriver
}

/// One pool object as the adapter observed it — the raw `dprc show` row a pool family
/// contributes, reported verbatim (pool-objects task 3.1; the adapter reports, the core
/// judges — PASS5-F1/ADR-0010 §4).
///
/// `label` is the MC label column exactly as read (a [`RawLabel`]): the empty string is
/// the empty column, the DPL/report-only sentinel (ADR-0001 §4) — never pre-judged into
/// ours/foreign here.
///
/// # Plugged and drawn are two independent facets (pool-objects design D10; DPBP-I2)
///
/// The board exposes two custody observables the census once collapsed into a proxy:
/// **plugged** — the object sits in the kernel's allocatable pool (DPBP-I2: allocatable ⟺
/// plugged ∧ allocator-bound), the trailing `plugged`/`unplugged` state token `dprc show`
/// prints; and **drawn** — a consumer actually holds it. They are orthogonal: a plugged
/// object is usually *free* (available to draw), and drawn-ness is NOT inferred from
/// plugged (the old `plugged ⇒ drawn` proxy is gone; V-POOL-6 rev 1–3 showed it made
/// managed surplus unreclaimable).
///
/// Drawn-ness is *discovered, never read*: restool has no draw column, so the shim reports
/// `drawn: false` and reclaim runs the unplug probe (`dprc assign --plugged=0`) — the MC's
/// in-use refusal IS the per-victim drawn signal, so the managed destroy path treats it as an
/// observation, skips the held victim, and tries the next candidate; the caller surfaces the
/// typed [`ShrinkBelowDraw`] only when the free candidates run out (pool-objects design D10;
/// `dpaa2_tools::orchestration::pool::dispatch_pool_deltas`). A twin/kernel-face that CAN read the draw sets
/// `drawn` from the observation, and [`census_of`] then splits the two facets straight through.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ObservedPoolObject {
    /// The concrete `family.ordinal` reference the destroy/prune verbs address.
    pub object: ObjectRef,
    /// The raw MC label column, verbatim (empty for the empty column ⇒ the DPL sentinel).
    pub label: RawLabel,
    /// Whether the row is plugged — in the kernel's allocatable pool (DPBP-I2). The board
    /// reports this; a reclaim victim is unplugged (probed) before it is destroyed.
    pub plugged: bool,
    /// Whether a consumer draws the object. Discovered, never read from `dprc show`: the
    /// shim reports `false` and the unplug probe surfaces the real draw; a twin or
    /// kernel-face that observes the draw sets it (pool-objects design D10).
    pub drawn: bool,
}

/// Pool-custody membership of one observed object, judged by its label against the
/// declared-name set — the individual-level twin of the count-level `born`/`foreign_free`
/// split (pool-objects design D3). It reuses [`judge_label`](crate::core::inventory), the
/// single home of the empty-label⇒DPL idiom, so the classification never drifts from the
/// inventory's (ADR-0010 §4 refined by ADR-0015).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PoolMembership {
    /// Reconciler-owned: the label is a declared consumer name (the model's `managed`
    /// set) — a free one is a shrink victim, a drawn one counts toward the requirement.
    Managed,
    /// DPL-born boot baseline (the empty-label ⇒ `"dpl"` sentinel; roadmap #14) —
    /// structurally prune-exempt and never a shrink victim.
    DplBorn,
    /// Undeclared and non-DPL-born — the prune target when free (pool-objects design D3).
    Foreign,
}

/// Judges one label's pool-custody membership against the declared-name set — the one
/// label law (pool-objects design D10): the empty column is the DPL/report-only sentinel,
/// structurally prune-exempt everywhere (ADR-0001 §4); a declared name is ours; any other
/// owner is foreign. The ours/foreign split delegates to the single judge
/// [`judge_label`](crate::core::inventory); the empty sentinel is read directly from the
/// empty label, never via a `"dpl"` string a foreign owner could spoof into exemption
/// (board rev1/rev3: the out-of-band empty-label dpbp is never a prune candidate). The
/// label-level custody predicate the root dpni prune and [`ObservedPoolObject::membership`]
/// share (pool-objects task 3.10).
#[must_use]
pub fn label_membership(label: &RawLabel, declared: &BTreeSet<ConstructName>) -> PoolMembership {
    if label.as_str().is_empty() {
        return PoolMembership::DplBorn;
    }
    match judge_label(label.as_str(), declared) {
        Availability::Free => PoolMembership::Managed,
        _ => PoolMembership::Foreign,
    }
}

impl ObservedPoolObject {
    /// Whether the object reads as free — undrawn (in the pool, not held by a consumer).
    /// The plugged facet is orthogonal (pool-objects design D10): a free object is usually
    /// plugged, and drawn-ness is never inferred from plugged.
    #[must_use]
    pub fn is_free(&self) -> bool {
        !self.drawn
    }

    /// Judges this object's custody membership against the declared-name set — delegates to
    /// [`label_membership`], the label-level home of the one label law (pool-objects design D10).
    #[must_use]
    pub fn membership(&self, declared: &BTreeSet<ConstructName>) -> PoolMembership {
        label_membership(&self.label, declared)
    }

    /// Whether this object is a reclaim victim at `scope`, given its custody `membership` — the
    /// row-level home of the count-level `prunable` gate (ADR-0020 decision 4; the model's
    /// `prunable` `scope == ChildScope or not(plugged)`). A [`Foreign`](PoolMembership::Foreign)
    /// victim at [`RootScope`](CustodyScope::RootScope) must be NOT plugged — a plugged root
    /// foreign is `fsl_mc_allocator`-bound residue prune must not reach; at
    /// [`ChildScope`](CustodyScope::ChildScope), or for a non-foreign membership, it is
    /// unrestricted (the child prunes a plugged foreign through the unplug probe). The count
    /// [`drift_disposition`] emits is already the never-plugged foreign count, so this aligns the
    /// concrete victims with that count.
    #[must_use]
    pub fn prunable_at(&self, scope: CustodyScope, membership: PoolMembership) -> bool {
        membership != PoolMembership::Foreign || scope == CustodyScope::ChildScope || !self.plugged
    }
}

/// Assembles the count-level [`PoolCensus`] from the raw observed rows of one (container,
/// pool-family) pair — the pure boundary between the adapter's verbatim observation and
/// the model's count vocabulary (pool-objects task 3.1; pool-objects design D2/D3).
///
/// The custody split reads the `drawn` facet straight through, never the plugged proxy
/// (pool-objects design D10): every `drawn` row counts `drawn`, every undrawn row `free`;
/// a free row then adds to `born` (DPL) or `foreign_free` (undeclared) per its
/// [`membership`](ObservedPoolObject::membership), or to neither when it is the
/// reconciler's own managed-free. A drawn row splits the same way: a *drawn* DPL-born adds to
/// `born_drawn` (netting a DPL boot object a consumer genuinely holds out of the draw guard;
/// pool-objects design D3, V-POOL-6) and a *drawn* foreign adds to `foreign_drawn` — its own
/// census facet, netted out of `managed` so it never masks a grow deficit (bead
/// dpaa2-controlplane-960.21). The facet lands at the census now; under the restool shim
/// `drawn` is always `false` (discovered by the unplug probe, not read), so a restool census
/// reads every row free and `foreign_drawn` is 0, while a kernel-face transport that READS the
/// draw makes the split live in production. `declared` is the same declared-name
/// recognition set the inventory judges labels against (ADR-0015), so the count-level
/// `born`/`born_drawn`/`foreign_free` match the inventory's per-object verdicts exactly. It also
/// tallies [`labeled_plugged`](PoolCensus::labeled_plugged) — every plugged row with a non-empty
/// label — the root residue's observed count (ADR-0020 decision 2).
#[must_use]
pub fn census_of(rows: &[ObservedPoolObject], declared: &BTreeSet<ConstructName>) -> PoolCensus {
    let population = i64::try_from(rows.len()).unwrap_or(i64::MAX);
    let mut free = 0i64;
    let mut drawn = 0i64;
    let mut born = 0i64;
    let mut foreign_free = 0i64;
    let mut foreign_free_plugged = 0i64;
    let mut born_drawn = 0i64;
    let mut foreign_drawn = 0i64;
    let mut labeled_plugged = 0i64;
    for row in rows {
        // A plugged row with any non-empty label is runtime-created residue (ADR-0020 decision 2).
        if row.plugged && !row.label.is_empty() {
            labeled_plugged += 1;
        }
        if row.drawn {
            drawn += 1; // the real draw facet, never inferred from plugged (pool-objects design D10)
            match row.membership(declared) {
                PoolMembership::DplBorn => born_drawn += 1,
                PoolMembership::Foreign => foreign_drawn += 1,
                PoolMembership::Managed => {}
            }
        } else {
            free += 1;
            match row.membership(declared) {
                PoolMembership::DplBorn => born += 1,
                PoolMembership::Foreign => {
                    foreign_free += 1;
                    // A plugged foreign is allocator-bound residue root prune must not reach (ADR-0020 decision 4).
                    if row.plugged {
                        foreign_free_plugged += 1;
                    }
                }
                PoolMembership::Managed => {}
            }
        }
    }
    PoolCensus::new(population, free, drawn, born, foreign_free, born_drawn)
        .with_foreign_free_plugged(foreign_free_plugged)
        .with_foreign_drawn(foreign_drawn)
        .with_labeled_plugged(labeled_plugged)
}

/// The kernel-poolable count of an observed pool family — the plugged rows only. A pool
/// entry is kernel-poolable exactly when it is plugged AND the `fsl_mc_allocator` has bound
/// it, and the allocator binds only plugged objects (an unplugged pool object is visible in
/// `dprc show` but invisible to the allocator; DPBP-I2, `docs/baseline/dpbp.md` :74-77). So
/// the plugged count is the kernel-poolable census the bind-satisfiability judgment reads
/// (ADR-0011: judge against the census) — the count-level twin of the model's `freePool`
/// size in `core/pools.qnt` `drawSatisfiable`, which [`judge_bind_probe`] compares against a
/// family's draw.
///
/// [`judge_bind_probe`]: crate::core::model::judge_bind_probe
#[must_use]
pub fn poolable(rows: &[ObservedPoolObject]) -> i64 {
    i64::try_from(rows.iter().filter(|r| r.plugged).count()).unwrap_or(i64::MAX)
}

/// The dpcon default priority count (`docs/baseline/dpcon.md` "Option inventory": 1–8,
/// **default 2**). Counts are the only plan input in phase 3.1, so a grown dpcon takes the
/// baseline default; a plan-carried priorities value is a later phase's concern.
///
/// # Panics
/// Never in practice: the fixed priority count 2 is within the MC create range 1..=8.
#[must_use]
pub fn dpcon_default_priorities() -> Priorities {
    Priorities::new(2).expect("the dpcon baseline default 2 is within the MC create range 1..=8")
}

#[cfg(test)]
mod tests {
    //! Parity of the census/sizing/convergence surface with
    //! `models/families/pool_lifecycle.qnt` `pool_lifecycle`: the ceiling gate
    //! (`censusRefusesAtCeilingTest`), the population arithmetic, converged and
    //! shrink-below-draw detection, the `Ceiling::Unknown` admit posture, and trio
    //! symmetry (one shape, three tags). The `compile_fail` witness that dpio has no
    //! variant lives on the [`PoolFamily`] rustdoc, not duplicated here.
    //!
    //! The `drift_disposition` tests mirror the phase-1 directed runs of
    //! `pool_lifecycle.qnt` by name: `idempotentReconvergeTest`, `convergenceGrowTest`,
    //! `freeOnlyShrinkTest`, `drawnNeverShrunkTest`, `shrinkBelowDrawRefusedTest` and
    //! `prunePreservesDplBornTest`, plus the ceiling cap, grow+prune co-occurrence, and a
    //! total-function edge sweep the model's simulate-only runs do not enumerate. The reclaim
    //! and refusal runs are child-scoped (ADR-0020 decision 3), so their drift tests pass
    //! [`CustodyScope::ChildScope`]; the root grow-only faces of `rootSurplusResidueTest`
    //! (ADR-0020) are the `pool_disposition`/`root_*` tests below.

    use super::*;

    // ---- linted-enum trio parity (ADR-0014) ----

    #[test]
    fn pool_family_variants_match_the_enum() {
        for f in PoolFamily::POOL_FAMILIES {
            assert!(POOL_FAMILY_VARIANTS.contains(&f.name()), "{}", f.name());
        }
        assert_eq!(PoolFamily::POOL_FAMILIES.len(), POOL_FAMILY_VARIANTS.len());
        let mut seen = POOL_FAMILY_VARIANTS.to_vec();
        seen.sort_unstable();
        seen.dedup();
        assert_eq!(
            seen.len(),
            POOL_FAMILY_VARIANTS.len(),
            "duplicate variant name"
        );
    }

    #[test]
    fn pool_family_maps_to_the_corpus_family() {
        assert_eq!(PoolFamily::Dpbp.family(), Family::Dpbp);
        assert_eq!(PoolFamily::Dpmcp.family(), Family::Dpmcp);
        assert_eq!(PoolFamily::Dpcon.family(), Family::Dpcon);
    }

    // ---- population arithmetic ----

    #[test]
    fn managed_excludes_the_free_born_and_the_split_holds() {
        // population = free + drawn; managed = population - born - foreign_free;
        // managed_free = free - born - foreign_free.
        let c = PoolCensus::new(5, 4, 1, 1, 1, 0);
        assert_eq!(c.population(), 5);
        assert_eq!(c.free(), 4);
        assert_eq!(c.drawn(), 1);
        assert_eq!(c.born(), 1);
        assert_eq!(c.foreign_free(), 1);
        assert_eq!(c.managed(), 3); // 5 - 1 born - 1 foreign_free
        assert_eq!(c.managed_free(), 2); // 4 free - 1 born - 1 foreign_free
    }

    // managed() nets a drawn foreign out, so a deficit masked only by one still enables grow (bead dpaa2-controlplane-960.21).
    #[test]
    fn managed_nets_the_drawn_foreign_so_grow_sees_the_deficit() {
        let ceiling = Ceiling::Counted(3);
        // Population 2, both drawn: one reconciler draw, one foreign draw; requirement 2.
        let c = PoolCensus::new(2, 0, 2, 0, 0, 0).with_foreign_drawn(1);
        assert_eq!(c.foreign_drawn(), 1);
        assert_eq!(
            c.managed(),
            1,
            "2 - foreign_drawn 1; the drawn foreign no longer counts"
        );
        assert!(
            c.grow_enabled(2, &ceiling),
            "a deficit masked only by a drawn foreign still enables grow"
        );
    }

    // The builder rejects a drawn-subset miscount (born_drawn + foreign_drawn > drawn) as an adapter error (bead dpaa2-controlplane-960.21).
    #[test]
    #[cfg(debug_assertions)]
    #[should_panic(expected = "drawn foreign and DPL-born subsets")]
    fn with_foreign_drawn_rejects_more_than_drawn() {
        let _ = PoolCensus::new(3, 1, 2, 0, 0, 1).with_foreign_drawn(2); // 1 + 2 > drawn 2
    }

    // ---- the ceiling gate (censusRefusesAtCeilingTest; DPBP-I7, ADR-0011) ----

    /// Counted is the live free count: a create admits while any unit is free, at ANY
    /// population, and refuses exactly at zero free (the V-CEIL-1 law, bead
    /// dpaa2-controlplane-b4c). Observed is a static bracket: population below it admits.
    #[test]
    fn census_refuses_at_ceiling_admits_below() {
        assert!(
            PoolCensus::new(2, 2, 0, 0, 0, 0).admits_create(&Ceiling::Counted(3)),
            "free units remain ⇒ admits"
        );
        assert!(
            PoolCensus::new(59, 5, 54, 0, 0, 0).admits_create(&Ceiling::Counted(5)),
            "an aged board (population 59, free 5) still admits — free is not population"
        );
        assert!(
            !PoolCensus::new(2, 0, 2, 0, 0, 0).admits_create(&Ceiling::Counted(0)),
            "zero free refuses, whatever the population"
        );
        let obs = Ceiling::Observed {
            n: 3,
            provenance: "test".to_owned(),
        };
        assert!(
            PoolCensus::new(2, 2, 0, 0, 0, 0).admits_create(&obs),
            "below bracket admits"
        );
        assert!(
            !PoolCensus::new(3, 3, 0, 0, 0, 0).admits_create(&obs),
            "at bracket refuses"
        );
    }

    #[test]
    fn unknown_ceiling_admits_with_no_refusal() {
        // Ceiling::Unknown has no model counterpart: admit-and-warn, never refuse.
        let c = PoolCensus::new(99, 99, 0, 0, 0, 0);
        assert!(c.admits_create(&Ceiling::Unknown));
        assert!(
            c.grow_enabled(200, &Ceiling::Unknown),
            "grow is never ceiling-blocked when Unknown"
        );
    }

    // ---- convergence predicates (growEnabled/shrinkEnabled/isConverged) ----

    #[test]
    fn grow_enabled_at_a_deficit_the_ceiling_admits() {
        let ceiling = Ceiling::Counted(3); // three free units
        assert!(PoolCensus::new(1, 1, 0, 1, 0, 0).grow_enabled(2, &ceiling)); // deficit + free ⇒ grow
        assert!(!PoolCensus::new(3, 3, 0, 1, 0, 0).grow_enabled(2, &ceiling)); // managed 2 == req 2
        // Deficit but zero free ⇒ no grow (the census gate wins, at any population).
        assert!(!PoolCensus::new(0, 0, 0, 0, 0, 0).grow_enabled(5, &Ceiling::Counted(0)));
    }

    #[test]
    fn shrink_enabled_only_with_a_free_managed_individual() {
        // Surplus (managed 2 > req 1) with a free managed ⇒ shrink.
        assert!(PoolCensus::new(2, 2, 0, 0, 0, 0).shrink_enabled(1));
        // Surplus but every managed is drawn (free is born only) ⇒ no free victim.
        assert!(!PoolCensus::new(3, 1, 2, 1, 0, 0).shrink_enabled(1)); // managed 2 > 1, managed_free 0
        // At the requirement ⇒ no shrink.
        assert!(!PoolCensus::new(2, 2, 0, 0, 0, 0).shrink_enabled(2));
    }

    #[test]
    fn converged_when_managed_meets_the_requirement() {
        // Idempotent target: managed == req, and neither grow nor shrink fires.
        let c = PoolCensus::new(2, 2, 0, 1, 0, 0); // managed 1
        assert!(c.converged(1));
        assert!(!c.grow_enabled(1, &Ceiling::Counted(3)));
        assert!(!c.shrink_enabled(1));
        assert!(!PoolCensus::new(2, 2, 0, 0, 0, 0).converged(1)); // managed 2 != 1
    }

    #[test]
    fn shrink_below_draw_is_requirement_under_drawn() {
        // req below the drawn count surfaces the refusal precondition.
        assert!(PoolCensus::new(2, 0, 2, 0, 0, 0).shrinks_below_draw(1)); // 1 < drawn 2
        assert!(!PoolCensus::new(2, 1, 1, 0, 0, 0).shrinks_below_draw(1)); // 1 == drawn 1, not below
    }

    // ---- trio symmetry: one shape, three tags ----

    #[test]
    fn every_pool_family_obeys_the_same_laws() {
        // The generic shape is tag-invariant: the same census drives the same judgments
        // for every pooled family (pool-objects design D1).
        let ceiling = Ceiling::Counted(3);
        for f in PoolFamily::POOL_FAMILIES {
            assert_eq!(f.family().as_str(), f.name().to_lowercase());
            let deficit = PoolCensus::new(1, 1, 0, 1, 0, 0); // managed 0, req 2
            assert!(deficit.grow_enabled(2, &ceiling), "{}", f.name());
            let surplus = PoolCensus::new(2, 2, 0, 0, 0, 0); // managed 2, req 1
            assert!(surplus.shrink_enabled(1), "{}", f.name());
            let converged = PoolCensus::new(1, 1, 0, 0, 0, 0); // managed 1
            assert!(converged.converged(1), "{}", f.name());
            let over_draw = PoolCensus::new(2, 0, 2, 0, 0, 0);
            assert!(over_draw.shrinks_below_draw(1), "{}", f.name());
        }
    }

    // ---- derived_requirement against a compiled plan ----

    #[test]
    fn derived_requirement_counts_companions_by_container_and_family() {
        use crate::core::model::{DpmacId, MacMode};
        use crate::intent::refuse::compile;
        use crate::intent::{Dataplane, Intent, Isolation, Port, Tenant, TenantRef};
        use crate::testkit::ref_inventory;

        // A userspace-poll consumer with a terminated port compiles to a plan carrying
        // its pooled companions in its own child container.
        let intent = Intent {
            tenants: vec![Tenant {
                name: "vpp".into(),
                dataplane: Dataplane::UserspacePoll,
                max_cores: 16,
                isolation: Isolation::Isolated,
                renamed: None,
                priority: None,
            }],
            ports: vec![Port {
                name: "wan0".into(),
                dpmac: DpmacId::new(7),
                rate: 10_000,
                tenant: TenantRef::from_name("vpp".into()),
                mac: None,
                mac_mode: MacMode::Assert,
                renamed: None,
            }],
            ..Intent::empty()
        };
        let compiled = compile(&intent, &ref_inventory(16)).expect("intent compiles");
        let child = Container::Child("vpp".into());

        // The requirement mirrors the plan's companion population, family by family, and
        // is read straight off the plan (ADR-0012, consumed unchanged).
        for f in PoolFamily::POOL_FAMILIES {
            let expected = i64::try_from(
                compiled
                    .plan
                    .objects
                    .iter()
                    .filter(|o| o.container() == &child && o.key().family == f.family())
                    .count(),
            )
            .unwrap();
            assert_eq!(
                derived_requirement(&compiled.plan, &child, f),
                expected,
                "{}",
                f.name()
            );
        }
        // A userspace-poll consumer draws at least one dpbp (ADR-0012), so the plan is
        // non-empty for the trio — the count is a real population, not a vacuous zero.
        assert!(derived_requirement(&compiled.plan, &child, PoolFamily::Dpbp) > 0);
    }

    // ---- drift_disposition: the count-level convergence (mirrors the phase-1 runs) ----

    // idempotentReconvergeTest: a converged census emits nothing, and a second pass over
    // the same census emits nothing again (idempotent + level-triggered).
    #[test]
    fn drift_disposition_is_empty_over_a_converged_census() {
        let c = PoolCensus::new(2, 2, 0, 0, 0, 0); // managed 2, no foreign
        let d = drift_disposition(
            PoolFamily::Dpbp,
            c,
            2,
            &Ceiling::Counted(3),
            CustodyScope::ChildScope,
        )
        .expect("converged");
        assert!(d.is_empty(), "{d:?}");
        let d2 = drift_disposition(
            PoolFamily::Dpbp,
            c,
            2,
            &Ceiling::Counted(3),
            CustodyScope::ChildScope,
        )
        .expect("converged");
        assert_eq!(d, d2);
        assert!(d2.is_empty());
    }

    // convergenceGrowTest: a deficit emits creates to the derived count, nothing else.
    #[test]
    fn drift_disposition_grows_to_the_deficit() {
        let c = PoolCensus::new(0, 0, 0, 0, 0, 0); // managed 0
        let d = drift_disposition(
            PoolFamily::Dpbp,
            c,
            2,
            &Ceiling::Counted(3),
            CustodyScope::ChildScope,
        )
        .expect("grows");
        assert_eq!(
            d,
            PoolDeltas {
                create: 2,
                destroy: 0,
                prune: 0
            }
        );
    }

    /// The grow is capped at the ceiling headroom; [`Ceiling::Unknown`] never caps
    /// (admit-and-warn). [`Ceiling::Counted`] and [`Ceiling::Observed`] cap differently (bead
    /// dpaa2-controlplane-b4c): Counted's free count IS the headroom (deficit 4, `Counted(3)` ⇒
    /// create 3), Observed's bracket subtracts the population (deficit 4, `Observed{3}` at
    /// population 1 ⇒ create 2).
    #[test]
    fn drift_disposition_caps_grow_at_headroom_and_unknown_is_uncapped() {
        let c = PoolCensus::new(1, 1, 0, 0, 0, 0); // managed 1, population 1
        let capped = drift_disposition(
            PoolFamily::Dpbp,
            c,
            5,
            &Ceiling::Counted(3),
            CustodyScope::ChildScope,
        )
        .expect("caps");
        assert_eq!(capped.create, 3);
        let obs = Ceiling::Observed {
            n: 3,
            provenance: "test".to_owned(),
        };
        assert_eq!(
            drift_disposition(PoolFamily::Dpbp, c, 5, &obs, CustodyScope::ChildScope)
                .expect("caps")
                .create,
            2
        );
        // Unknown is never ceiling-blocked: the full deficit of 4.
        let uncapped = drift_disposition(
            PoolFamily::Dpbp,
            c,
            5,
            &Ceiling::Unknown,
            CustodyScope::ChildScope,
        )
        .expect("uncapped");
        assert_eq!(uncapped.create, 4);
    }

    /// The spec scenario "An aged board still plans the draw" (capacity-census spec; the
    /// V-ROLLBACK-1 rev4b shape, bead dpaa2-controlplane-b4c): population meets or exceeds the
    /// live free count while the intent needs more and free units remain — the draw is planned
    /// (up to the free count), never silently dropped. The old conflation (population < n) read
    /// grow off and planned create 0, vanishing the draw from plan/admission.
    #[test]
    fn an_aged_board_still_plans_the_draw() {
        // population 59, free 5 (drawn 54), managed 59; intent needs 65 ⇒ deficit 6.
        let aged = PoolCensus::new(59, 5, 54, 0, 0, 0);
        assert_eq!(aged.managed(), 59);
        assert!(
            aged.admits_create(&Ceiling::Counted(5)),
            "free units remain ⇒ a create is admitted despite population > free"
        );
        assert!(
            aged.grow_enabled(65, &Ceiling::Counted(5)),
            "deficit 6 with free units ⇒ grow enabled"
        );
        let d = drift_disposition(
            PoolFamily::Dpbp,
            aged,
            65,
            &Ceiling::Counted(5),
            CustodyScope::ChildScope,
        )
        .expect("grows");
        assert_eq!(
            d.create, 5,
            "creates min(deficit 6, free 5) — the draw never vanishes"
        );
        // Zero free is the one refusal: a create is disabled and the grow plans nothing.
        let dry = PoolCensus::new(59, 0, 59, 0, 0, 0);
        assert!(
            !dry.admits_create(&Ceiling::Counted(0)),
            "zero free refuses"
        );
        assert_eq!(
            drift_disposition(
                PoolFamily::Dpbp,
                dry,
                65,
                &Ceiling::Counted(0),
                CustodyScope::ChildScope,
            )
            .expect("no refusal, just a disabled grow")
            .create,
            0,
            "zero free ⇒ create 0"
        );
    }

    /// The aged-board rule on dpcon's minted `swpch.2wq` count (V-DPCON-2; bead
    /// dpaa2-controlplane-qry): 64 dpcon stand and the listing reads 48 free, so free !=
    /// total - population (112 - 64). The grow prices the live free alone, never a bracket.
    #[test]
    fn an_aged_board_prices_the_dpcon_live_free_alone() {
        let aged = PoolCensus::new(64, 0, 64, 0, 0, 0);
        let d = drift_disposition(
            PoolFamily::Dpcon,
            aged,
            128,
            &Ceiling::Counted(48),
            CustodyScope::ChildScope,
        )
        .expect("grows");
        assert_eq!(d.create, 48, "min(deficit 64, live free 48)");
    }

    // freeOnlyShrinkTest: a surplus emits destroys, bounded by the free managed count.
    #[test]
    fn drift_disposition_shrinks_the_surplus() {
        let c = PoolCensus::new(3, 3, 0, 0, 0, 0); // managed 3, all free
        let d = drift_disposition(
            PoolFamily::Dpbp,
            c,
            2,
            &Ceiling::Counted(9),
            CustodyScope::ChildScope,
        )
        .expect("shrinks");
        assert_eq!(
            d,
            PoolDeltas {
                create: 0,
                destroy: 1,
                prune: 0
            }
        );
    }

    // drawnNeverShrunkTest: a surplus with some drawn (but requirement >= draw) shrinks only
    // through free individuals — destroy never exceeds the free managed count.
    #[test]
    fn drift_disposition_destroy_is_bounded_by_free_managed() {
        let c = PoolCensus::new(4, 3, 1, 0, 0, 0); // managed 4, free 3, drawn 1
        let d = drift_disposition(
            PoolFamily::Dpbp,
            c,
            2,
            &Ceiling::Counted(9),
            CustodyScope::ChildScope,
        )
        .expect("shrinks");
        assert_eq!(d.destroy, 2); // surplus 2, and 2 <= managed_free 3
        assert!(
            d.destroy <= c.managed_free(),
            "destroy stays within the free managed set"
        );
    }

    // shrinkBelowDrawRefusedTest: a requirement below the drawn count refuses by name and
    // count, emits no deltas, renders, and folds to Error::ShrinkBelowDraw.
    #[test]
    fn drift_disposition_refuses_below_draw() {
        let c = PoolCensus::new(2, 0, 2, 0, 0, 0); // drawn 2
        let err = drift_disposition(
            PoolFamily::Dpcon,
            c,
            1,
            &Ceiling::Counted(3),
            CustodyScope::ChildScope,
        )
        .unwrap_err();
        assert_eq!(
            err,
            ShrinkBelowDraw {
                family: PoolFamily::Dpcon,
                requirement: 1,
                drawn: 2
            }
        );
        let rendered = err.to_string();
        assert!(rendered.contains("Dpcon"), "{rendered}");
        assert!(
            rendered.contains('1') && rendered.contains('2'),
            "{rendered}"
        );
        let e: Error = err.into();
        assert!(matches!(e, Error::ShrinkBelowDraw(typed) if typed == err));
    }

    // prunePreservesDplBornTest: a foreign-free member is pruned, the DPL-born is not (it is
    // not counted foreign, so it never enters the prune emission).
    #[test]
    fn drift_disposition_prunes_foreign_never_born() {
        let c = PoolCensus::new(3, 3, 0, 1, 1, 0); // managed 1, born 1, foreign 1
        let d = drift_disposition(
            PoolFamily::Dpbp,
            c,
            1,
            &Ceiling::Counted(9),
            CustodyScope::ChildScope,
        )
        .expect("prunes");
        assert_eq!(
            d,
            PoolDeltas {
                create: 0,
                destroy: 0,
                prune: 1
            }
        );
        assert_eq!(d.prune, c.foreign_free()); // exactly the foreign-free, the born untouched
        assert!(!d.is_empty());
    }

    // Grow and prune co-occur: a deficit standing alongside foreign free objects emits both
    // in one pass — why the emission is a deltas struct, not a single verdict.
    #[test]
    fn drift_disposition_grows_and_prunes_together() {
        let c = PoolCensus::new(2, 2, 0, 0, 1, 0); // managed 1, one foreign-free
        let d = drift_disposition(
            PoolFamily::Dpbp,
            c,
            3,
            &Ceiling::Counted(5),
            CustodyScope::ChildScope,
        )
        .expect("grow+prune");
        assert_eq!(
            d,
            PoolDeltas {
                create: 2,
                destroy: 0,
                prune: 1
            }
        );
    }

    // Trio symmetry: one shape, three tags — the same census drives the same deltas for
    // every pooled family (pool-objects design D1).
    #[test]
    fn drift_disposition_is_tag_invariant() {
        let c = PoolCensus::new(2, 2, 0, 0, 1, 0); // managed 1, one foreign-free
        let mut seen = None;
        for f in PoolFamily::POOL_FAMILIES {
            let d = drift_disposition(f, c, 3, &Ceiling::Counted(5), CustodyScope::ChildScope)
                .expect("ok");
            match seen {
                None => seen = Some(d),
                Some(prev) => assert_eq!(prev, d, "{}", f.name()),
            }
        }
    }

    // Total-function property: a handful of edge censuses return (Ok or the refusal) without
    // panic, and any deltas emitted are non-negative.
    #[test]
    fn drift_disposition_is_total_over_edge_censuses() {
        let edges = [
            PoolCensus::new(0, 0, 0, 0, 0, 0), // all zeros
            PoolCensus::new(2, 0, 2, 0, 0, 0), // requirement 0 with drawn > 0 ⇒ refusal
            PoolCensus::new(2, 2, 0, 0, 2, 0), // foreign-only pool
            PoolCensus::new(3, 3, 0, 1, 1, 0), // born + foreign together
        ];
        for c in edges {
            for ceiling in [Ceiling::Counted(2), Ceiling::Unknown] {
                match drift_disposition(PoolFamily::Dpmcp, c, 0, &ceiling, CustodyScope::ChildScope)
                {
                    Ok(d) => assert!(
                        d.create >= 0 && d.destroy >= 0 && d.prune >= 0,
                        "non-negative deltas for {c:?}"
                    ),
                    Err(refusal) => assert_eq!(refusal.family, PoolFamily::Dpmcp),
                }
            }
        }
    }

    // ---- root grow-only scope (ADR-0020; twins rootSurplusResidueTest) ----

    /// rootSurplusResidueTest face 1: a managed surplus at root emits no destroy; it reports reboot-required residue (ADR-0020).
    #[test]
    fn pool_disposition_reports_a_root_managed_surplus_as_residue() {
        let c = PoolCensus::new(1, 1, 0, 0, 0, 0);
        let d = drift_disposition(
            PoolFamily::Dpbp,
            c,
            0,
            &Ceiling::Counted(3),
            CustodyScope::RootScope,
        )
        .expect("root never refuses");
        assert_eq!(d.destroy, 0, "root capacity is grow-only: no destroy");
        assert_eq!(
            pool_disposition(PoolFamily::Dpbp, c.managed(), 0),
            PoolDisposition::RebootRequired(PoolResidue {
                family: PoolFamily::Dpbp,
                observed: 1,
                required: 0,
            })
        );
        assert_eq!(
            pool_disposition(PoolFamily::Dpbp, 0, 0),
            PoolDisposition::Converged
        );
        let text = PoolResidue {
            family: PoolFamily::Dpbp,
            observed: 1,
            required: 0,
        }
        .to_string();
        assert!(
            text.contains("observed 1") && text.contains("until a reboot"),
            "{text}"
        );
    }

    /// rootSurplusResidueTest face 2: at root only a never-plugged foreign is pruned; a plugged one is residue (ADR-0020 decision 4).
    #[test]
    fn root_prune_reaches_never_plugged_foreign_only() {
        let c = PoolCensus::new(2, 2, 0, 0, 2, 0).with_foreign_free_plugged(1);
        assert_eq!(c.foreign_free(), 2);
        assert_eq!(c.foreign_free_unplugged(), 1);
        let d = drift_disposition(
            PoolFamily::Dpbp,
            c,
            0,
            &Ceiling::Counted(9),
            CustodyScope::RootScope,
        )
        .expect("root never refuses");
        assert_eq!(
            d.prune, 1,
            "only the never-plugged foreign is a root prune target"
        );
        assert_eq!(d.destroy, 0);
        let child = drift_disposition(
            PoolFamily::Dpbp,
            c,
            0,
            &Ceiling::Counted(9),
            CustodyScope::ChildScope,
        )
        .expect("child prunes both");
        assert_eq!(
            child.prune, 2,
            "child prune reaches the whole foreign-free set"
        );
    }

    /// rootSurplusResidueTest face 3: root drawn-ness is unobservable, so a requirement below draw never refuses at root (ADR-0020 decision 3).
    #[test]
    fn root_never_refuses_below_draw() {
        let c = PoolCensus::new(2, 0, 2, 0, 0, 0); // drawn 2, requirement 1 ⇒ below draw
        assert!(c.shrinks_below_draw(1), "the census predicate still holds");
        assert!(
            drift_disposition(
                PoolFamily::Dpbp,
                c,
                1,
                &Ceiling::Counted(3),
                CustodyScope::ChildScope
            )
            .is_err(),
            "child refuses a requirement below draw"
        );
        let d = drift_disposition(
            PoolFamily::Dpbp,
            c,
            1,
            &Ceiling::Counted(3),
            CustodyScope::RootScope,
        )
        .expect("root never refuses below draw");
        assert_eq!(d.destroy, 0, "root destroys nothing");
    }

    /// rootSurplusResidueTest face 4 (ADR-0020 decision 2): at an empty intent the grown root
    /// objects still wear a consumer label but declare no consumer, so `managed` reads zero; the
    /// residue reads the labeled-plugged count instead, which fires. An unlabeled (DPL boot) pool
    /// stays silent.
    #[test]
    fn labeled_plugged_is_the_root_residue_observed_at_an_empty_intent() {
        let declared = declared_set(&[]); // an empty intent declares no consumer
        let grown: Vec<ObservedPoolObject> = (0..3).map(|n| pool_row(n, "kern0", false)).collect();
        let c = census_of(&grown, &declared);
        assert_eq!(c.managed(), 0, "an undeclared label reads managed zero");
        assert_eq!(c.labeled_plugged(), 3, "three plugged rows wear a label");
        assert_eq!(
            pool_disposition(PoolFamily::Dpbp, c.labeled_plugged(), 0),
            PoolDisposition::RebootRequired(PoolResidue {
                family: PoolFamily::Dpbp,
                observed: 3,
                required: 0,
            }),
            "the residue fires where managed would have been silent"
        );

        // An unlabeled (empty-column) plugged pool is the DPL boot baseline: never residue.
        let boot: Vec<ObservedPoolObject> = (0..3).map(|n| pool_row(n, "", false)).collect();
        let b = census_of(&boot, &declared);
        assert_eq!(
            b.labeled_plugged(),
            0,
            "the empty-label boot pool is exempt"
        );
        assert_eq!(
            pool_disposition(PoolFamily::Dpbp, b.labeled_plugged(), 0),
            PoolDisposition::Converged,
            "the DPL baseline is silent"
        );
    }

    // ---- census_of: raw rows fold into the count vocabulary (pool-objects design D3) ----

    fn declared_set(names: &[&str]) -> BTreeSet<ConstructName> {
        names.iter().map(|n| ConstructName::from(*n)).collect()
    }

    fn pool_row(ord: u32, raw: &str, drawn: bool) -> ObservedPoolObject {
        row(ord, raw, true, drawn)
    }

    fn row(ord: u32, raw: &str, plugged: bool, drawn: bool) -> ObservedPoolObject {
        ObservedPoolObject {
            object: ObjectRef::new(Family::Dpbp, ord),
            label: RawLabel::from(raw),
            plugged,
            drawn,
        }
    }

    // The observation mapping (pool-objects design D10; DPBP-I2), one row per case.
    #[test]
    fn census_of_maps_born_foreign_free_and_the_draw_facet() {
        let declared = declared_set(&["vpp"]);
        let rows = vec![
            pool_row(0, "", false),       // empty ⇒ DPL, undrawn ⇒ born
            pool_row(1, "vpp", false),    // declared ⇒ ours, undrawn ⇒ managed-free
            pool_row(2, "vpp", true),     // declared ⇒ ours, drawn
            pool_row(3, "vendor", false), // foreign, undrawn ⇒ foreign_free
            pool_row(4, "vendor", true),  // foreign, drawn
        ];
        let c = census_of(&rows, &declared);
        assert_eq!(c.population(), 5);
        assert_eq!(c.free(), 3); // rows 0, 1, 3
        assert_eq!(c.drawn(), 2); // rows 2, 4
        assert_eq!(c.born(), 1); // row 0
        assert_eq!(c.foreign_free(), 1); // row 3
        assert_eq!(c.born_drawn(), 0); // no drawn DPL-born row here
        assert_eq!(c.foreign_drawn(), 1); // row 4: a drawn foreign is its own facet
        assert_eq!(c.managed_free(), 1); // row 1: free 3 - born 1 - foreign_free 1
        assert_eq!(c.managed(), 2); // pop 5 - born 1 - foreign_free 1 - born_drawn 0 - foreign_drawn 1
        assert_eq!(c.free() + c.drawn(), c.population());
    }

    // Plugged and drawn are independent: the DPL boot pool the board reports plugged (empty-label, undrawn) is `born`, never drawn, so a grow lands on top of it with no refusal (V-POOL-6; pool-objects design D10/D3).
    #[test]
    fn census_splits_plugged_from_drawn_independently() {
        let declared = declared_set(&[]); // the DPL boot pool wears no declared consumer name
        let rows: Vec<ObservedPoolObject> = (0..52).map(|n| row(n, "", true, false)).collect();
        let c = census_of(&rows, &declared);
        assert_eq!(c.population(), 52);
        assert_eq!(poolable(&rows), 52); // plugged ⇒ every row is allocator-poolable
        assert_eq!(c.drawn(), 0); // ...yet none is drawn: the facets are independent
        assert_eq!(c.born(), 52); // all 52 are the free DPL boot pool
        assert_eq!(c.born_drawn(), 0);
        assert_eq!(c.drawn_managed(), 0); // the draw guard sees no live consumer
        assert_eq!(c.managed(), 0); // the boot pool counts nothing toward the requirement
        assert!(
            !c.shrinks_below_draw(19),
            "the DPL boot pool never forces the refusal"
        );
        let d = drift_disposition(
            PoolFamily::Dpmcp,
            c,
            19,
            &Ceiling::Counted(80),
            CustodyScope::ChildScope,
        )
        .expect("a grow, not a refusal");
        assert_eq!(
            d,
            PoolDeltas {
                create: 19,
                destroy: 0,
                prune: 0
            }
        );
    }

    // A genuinely drawn foreign is count-indistinguishable from a drawn managed one, so it folds into the draw guard and biases to the ShrinkBelowDraw refusal (pool-objects design D2).
    #[test]
    fn drawn_foreign_biases_to_the_refusal() {
        let declared = declared_set(&["vpp"]);
        let rows: Vec<ObservedPoolObject> = (0..52).map(|n| pool_row(n, "vendor", true)).collect();
        let c = census_of(&rows, &declared);
        assert_eq!(c.drawn(), 52);
        assert_eq!(c.born_drawn(), 0); // a foreign label is not the DPL sentinel
        assert_eq!(c.drawn_managed(), 52); // foreign-drawn folds in, conservatively
        assert!(c.shrinks_below_draw(19));
        let err = drift_disposition(
            PoolFamily::Dpmcp,
            c,
            19,
            &Ceiling::Counted(80),
            CustodyScope::ChildScope,
        )
        .unwrap_err();
        assert_eq!(
            err,
            ShrinkBelowDraw {
                family: PoolFamily::Dpmcp,
                requirement: 19,
                drawn: 52
            }
        );
    }

    #[test]
    fn census_of_over_an_all_free_managed_pool_is_convergeable() {
        // All rows ours and free ⇒ born/foreign_free zero, so it converges at the managed count.
        let declared = declared_set(&["vpp"]);
        let rows = vec![pool_row(0, "vpp", false), pool_row(1, "vpp", false)];
        let c = census_of(&rows, &declared);
        assert_eq!(c.born(), 0);
        assert_eq!(c.foreign_free(), 0);
        assert_eq!(c.managed(), 2);
        assert!(c.converged(2));
    }

    // poolable counts the plugged rows only — the allocator-bound census, orthogonal to the draw facet (DPBP-I2).
    #[test]
    fn poolable_counts_plugged_only() {
        let rows = vec![
            row(0, "vpp", true, false),  // plugged ⇒ allocator-bound ⇒ poolable
            row(1, "vpp", false, false), // unplugged ⇒ invisible to the allocator
            row(2, "", true, false),     // plugged DPL boot object ⇒ still poolable
            row(3, "vpp", true, true),   // plugged AND drawn ⇒ still poolable
        ];
        assert_eq!(poolable(&rows), 3);
        assert_eq!(poolable(&[]), 0);
    }

    #[test]
    fn membership_is_the_one_label_law() {
        let declared = declared_set(&["wan0"]);
        assert_eq!(
            pool_row(0, "", false).membership(&declared),
            PoolMembership::DplBorn
        );
        assert_eq!(
            pool_row(0, "wan0", false).membership(&declared),
            PoolMembership::Managed
        );
        assert_eq!(
            pool_row(0, "vendor", false).membership(&declared),
            PoolMembership::Foreign
        );
        // A literal `"dpl"` owner label is foreign, NOT the empty-column sentinel — it must not spoof the DPL-born exemption (board rev1/rev3).
        assert_eq!(
            pool_row(0, "dpl", false).membership(&declared),
            PoolMembership::Foreign
        );
        // The label-level predicate the root dpni prune shares reads the three arms directly.
        assert_eq!(
            label_membership(&RawLabel::from("wan0"), &declared),
            PoolMembership::Managed
        );
        assert_eq!(
            label_membership(&RawLabel::from("vendor"), &declared),
            PoolMembership::Foreign
        );
        assert_eq!(
            label_membership(&RawLabel::from(""), &declared),
            PoolMembership::DplBorn
        );
    }

    // prunable_at is the row-level `prunable` gate (ADR-0020 decision 4): a plugged root foreign
    // is allocator-bound residue prune must not reach; a child plugged foreign is reclaimed
    // through the probe.
    #[test]
    fn prunable_at_refuses_root_plugged_foreign_admits_child() {
        let plugged_foreign = row(0, "vendor", true, false);
        assert!(
            !plugged_foreign.prunable_at(CustodyScope::RootScope, PoolMembership::Foreign),
            "a plugged root foreign is residue, never a prune victim"
        );
        assert!(
            plugged_foreign.prunable_at(CustodyScope::ChildScope, PoolMembership::Foreign),
            "a child prunes a plugged foreign through the probe"
        );
        // A never-plugged root foreign is the prune target; a non-foreign membership is unrestricted.
        assert!(
            row(1, "vendor", false, false)
                .prunable_at(CustodyScope::RootScope, PoolMembership::Foreign)
        );
        assert!(
            plugged_foreign.prunable_at(CustodyScope::RootScope, PoolMembership::Managed),
            "a managed victim is not gated by the foreign-plugged rule"
        );
    }
}
