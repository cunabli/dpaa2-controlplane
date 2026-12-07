//! The identity-across-time matcher: the Rust twin of `models/intent/match.qnt`
//! (`matchRelation`) and the decision-12 disruption classing of
//! `models/intent/observed.qnt` (ADR-0015 decisions 8-13; openspec change
//! `intent-layer`, task 6.5, bead gqf.54).
//!
//! When the operator edits the intent and the board already carries objects a prior
//! converge created, the compiler's clean-boot derivation is not enough: the
//! reconciler must *re-associate* each edited construct to the standing object that
//! carries it, so a rename relabels rather than destroys and a rewire is not mistaken
//! for a rename. [`match_board`] is that re-association as a pure, total verdict
//! producer — no I/O, no serde (design D10; restool-baseline) — running the same four-stage relation the
//! model checks, on real [`ConstructName`]s and [`DpmacId`] anchor sets:
//!
//! 0. **Duplicate refusal** (design D4; matcher-unification). A dprc, dpsw, or dpdmux
//!    construct whose (family, container, label) labels two or more board objects
//!    refuses [`Ambiguity`] before any rung binds, configs unread.
//! 1. **Anchor rung** (decision 9, anchor-first). Every anchored [`MatchObject`] binds
//!    the same-family [`BoardObject`] whose anchor set is equal; label and `renamed`
//!    are ignored, because the hardware vouches for the identity. Renaming an anchored
//!    port is therefore free; moving it to another dpmac changes the anchor set, so it
//!    binds nothing here and falls to create+remove — a rewire, not a rename, and the
//!    anchor wins.
//!
//!    **1b. Peer rung** (design D1; matcher-unification). Every still-free unanchored
//!    [`MatchObject`] with a wired end binds the unused board object of its (family,
//!    container) observed wired to that same end — the wire is an anchor.
//! 2. **Label pass 1** (decision 10 rule ii, the swap fix). Every still-free
//!    unanchored [`MatchObject`] binds the unused board object of its (family,
//!    container) whose label equals its name; several candidates bind by min handle
//!    when their configs agree (design D2; matcher-unification) and are deferred when
//!    they differ — EXCEPT a *contested* rename source: a board object labelled by
//!    some `renamed.from` whose config disagrees with that exact claimant. The
//!    exclusion is gated on config (not flat) so the widening self-neutralizes: once a
//!    converge has carried the labels the exact bind is sound (decision 11
//!    indiscernibility) and the `from` matches nothing, whereas a flat exclusion would
//!    oscillate forever.
//! 3. **Label pass 2** (decision 10, the rename widening). Every still-free unanchored
//!    [`MatchObject`] carrying `renamed.from` binds the unused object of its (family,
//!    container) labelled by its `from`; these are the rename set (each lowers to a
//!    [`crate::plan::Transition::SetLabel`]).
//! 4. **Leftover rung** (decision 11, indiscernibility; design D5; matcher-unification).
//!    First the label collisions: a still-free compiled object whose name labels
//!    several unused rows of its (family, container) binds a row of equal config; rows
//!    left that still differ in config REFUSE [`Ambiguity`] keyed by that label, rows
//!    sharing one config bind by min handle. Then the label-blind remainder per
//!    (family, container): two or more board objects with a compiled object wanting
//!    one and configs not all interchangeable REFUSES [`Ambiguity`] with no label — a
//!    guess could rewire hardware; all-equal admits any bijection; a lone candidate
//!    binds; the rest create/remove.
//!
//! The verdict is `{ pairs, renamed, created, removed }` in the construct-name world.
//! Lowering a pair into actuation — a relabel to [`crate::plan::Transition::SetLabel`] —
//! happens at the plan seam, not here (the parcel review's ratified decision 4); the
//! disruption class of every relabel and of the plan as a whole is
//! [`MatchPlan::headline`], transcribed from the model's `planClass`/`pairClass`. The
//! class vocabulary itself is [`crate::plan::Class`], shared with the reconciler's
//! [`crate::plan::Transition`] classing so one `--allow` gate covers the merged headline.

use std::collections::{BTreeMap, BTreeSet};

use crate::core::family::Family;
use crate::core::model::{DpmacId, DprcId, ObjectRef};
use crate::core::types::{ConstructName, TenantName};
use crate::families::pool_lifecycle::ObservedPoolObject;
use crate::intent::compiled::{
    Attributes, CompiledPlan, Container, Edge, ObjectKey, PlannedObject,
};
use crate::intent::{Dataplane, Isolation};
use crate::plan::Class;
use crate::plan::dprc::ObservedContainer;

/// The opaque MC handle addressing one board object — `family.N` (ADR-0010),
/// abstracted from any one family so a dpsw or dprc board object bolts on later
/// without a rewrite. It is NEVER identity across time (ADR-0015 decision 8): the
/// matcher binds by anchor and label, never by handle; the handle is only the address
/// a relabel targets and the deterministic min tie-break (`observed.qnt` `id`,
/// `pickMinId`).
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub struct Handle(u32);

impl Handle {
    /// Wraps a raw MC index.
    #[must_use]
    pub const fn new(index: u32) -> Self {
        Self(index)
    }

    /// The raw MC index — the last-resort accessor for the fresh-handle tie-break.
    #[must_use]
    pub const fn into_inner(self) -> u32 {
        self.0
    }
}

impl std::fmt::Display for Handle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "N={}", self.0)
    }
}

/// The config-bearing projection the matcher compares (ADR-0015 decision 11).
///
/// Two same-family unanchored constructs are *indiscernible* exactly when their facets
/// are `Eq`; the leftover rung then admits any bijection between them, and pass 1's
/// exclusion self-neutralizes once configs agree. The facet MUST carry only the
/// attributes that distinguish two such constructs — never the name, an ordinal, or
/// the `renamed`/`from` clause, whose inclusion would make two indiscernible objects
/// compare unequal and so break decision-11 soundness and rename self-neutralization.
/// The model abstracts the whole tuple to an `int`; this is the real projection the
/// twin compares (ADR-0015: "the Rust twin runs the same relation on real strings").
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub enum ConfigFacet {
    /// An anchored construct's config is never compared — the anchor decides its
    /// identity (decision 9), so this placeholder stands in and two anchored objects
    /// of a family are trivially interchangeable. It is also the constant facet the
    /// projections use for families with no config read-back, making rows fungible by
    /// construction.
    Anchored,
    /// A link, projected to its two tenant-interface ends: parallel links between the
    /// same tenant pair are told apart by where they land, never by name or `renamed`.
    Link {
        /// The tenants whose interfaces terminate the wire, `a` then `b`.
        ends: (TenantName, TenantName),
    },
    /// A tenant, projected to its dataplane, core budget, isolation, and pool
    /// (decision 11) — the attributes two same-owner tenants can differ on, and
    /// nothing else (never the name, an ordinal, or the `renamed` clause).
    Tenant {
        /// Where the tenant's dataplane runs.
        dataplane: Dataplane,
        /// The core budget the derived thread count fits under.
        max_cores: i64,
        /// The tenant's place in the container tree.
        isolation: Isolation,
        /// The public holder a restricted tenant draws inside (empty when absent).
        ///
        /// Bead 093.7 (vocabulary-v2 4b.1): once [`Isolation::Restricted`] carries
        /// its pool payload (D1; restool-baseline), this flat `pool` is a *deliberate* second reading
        /// of that payload — the matcher compares two same-owner tenants
        /// attribute-by-attribute, so it flattens the holder name into its own facet
        /// field rather than re-deriving it from the `isolation` variant. Kept, not
        /// re-keyed; the model twin is a Rust-only projection explained in the
        /// 093.7 note on `observed.qnt`'s config facet (decision 11).
        pool: TenantName,
    },
}

/// One compiled construct the matcher re-associates, at the grain the ladder matches
/// (`match.qnt` `CompiledObject`): its family, the construct name that is its
/// cross-time identity and its intended label (decisions 1 and 13 — the name IS the
/// label), the hardware anchor it derives (decision 9: the wired dpmac set, empty for
/// an unanchored construct such as a link), its config facet (decision 11), and the
/// `renamed = { from }` clause the operator declared (decision 10; `None` when absent).
/// One construct name may derive several rows (a software-fabric forwarder's
/// per-member dpnis); `row` tells them apart and is never matched on.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub struct MatchObject {
    /// The object family.
    pub family: Family,
    /// The construct name — its cross-time identity and its label byte-for-byte.
    pub name: ConstructName,
    /// Which of the construct's rows this is (never matched on).
    pub row: u32,
    /// The container the row lives in.
    pub container: Container,
    /// The wired dpmac anchor set (empty ⇒ unanchored).
    pub anchor: BTreeSet<DpmacId>,
    /// The key of the end the row is wired to, `None` when unwired (design D1; matcher-unification).
    pub peer: Option<ConstructName>,
    /// The config-bearing projection (decision 11).
    pub config: ConfigFacet,
    /// The declared `renamed.from`, or `None` — the temporary widening of decision 10.
    pub from: Option<ConstructName>,
}

/// One object a prior converge left on the board, as read back (`match.qnt`
/// `Observed`). `handle` is the opaque MC handle — never identity across time
/// (decision 8), only a deterministic tie-break and the address a relabel targets;
/// `label` is the set-label seam (`None` ⇒ drift, never-written, or wiped by a
/// firmware reset); `anchor` is hardware-vouched; `config` the facet the matcher
/// compares.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub struct BoardObject {
    /// The object family.
    pub family: Family,
    /// The MC handle addressing the object (never identity).
    pub handle: Handle,
    /// The set-label seam, `None` when drifted or never written.
    pub label: Option<ConstructName>,
    /// The container the object lives in.
    pub container: Container,
    /// The hardware-vouched dpmac anchor set (empty ⇒ unanchored).
    pub anchor: BTreeSet<DpmacId>,
    /// The key of the end the object is observed wired to, `None` when unwired.
    pub peer: Option<ConstructName>,
    /// The config-bearing projection (decision 11).
    pub config: ConfigFacet,
}

/// A binding of one compiled construct to one standing board handle (`match.qnt`
/// `MatchPair`).
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub struct MatchPair {
    /// The compiled construct the object now carries.
    pub compiled: MatchObject,
    /// The board handle it bound.
    pub handle: Handle,
}

/// The only ambiguity a match can hit (ADR-0015 decision 11): two or more unanchored
/// candidates of one (family, container, label) whose configs are not all
/// interchangeable — a guess that could rewire hardware, so the converge refuses by
/// name rather than guess (`match.qnt` `MatchRefusal`).
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub struct Ambiguity {
    /// The family that refused.
    pub family: Family,
    /// The container that refused.
    pub container: Container,
    /// The label the candidates share, `None` when they carry no label discriminator.
    pub label: Option<ConstructName>,
}

/// The plan a successful match yields (`match.qnt` `Plan`): the bindings, the subset
/// of them that consumed a rename widening (decision 10 pass 2 — self-neutralization
/// watches this go empty on a converged board), the compiled constructs that matched
/// nothing (to create) and the board handles that matched nothing (to remove).
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct MatchPlan {
    /// Every binding.
    pub pairs: BTreeSet<MatchPair>,
    /// The bindings that consumed a rename widening (a subset of `pairs`).
    pub renamed: BTreeSet<MatchPair>,
    /// Compiled constructs that matched nothing — create fresh.
    pub created: BTreeSet<MatchObject>,
    /// Board handles that matched nothing — remove.
    pub removed: BTreeSet<Handle>,
}

impl MatchPlan {
    /// The plan's headline disruption class (ADR-0015 decision 12; `observed.qnt`
    /// `planClass`): the maximum over its parts, the class converge gates on and
    /// dry-run reports. Every create and every remove is [`Class::Disruptive`]; each
    /// matched pair contributes its [`pair_class`], which needs the board object as it
    /// stood before the converge (`pre_board`) to read the prior label. Shares
    /// [`Class`] with [`crate::plan::Plan::headline`] so `--allow` gates the merged headline.
    ///
    /// # Panics
    /// Panics only on a corrupt plan — a pair whose handle names no object in
    /// `pre_board`. [`match_board`] never produces one (every pair binds a standing
    /// board object), so the invariant holds for any plan it returns.
    #[must_use]
    pub fn headline(&self, pre_board: &BTreeSet<BoardObject>) -> Class {
        let new_labels: BTreeSet<ConstructName> = self
            .pairs
            .iter()
            .map(|p| p.compiled.name.clone())
            .chain(self.created.iter().map(|c| c.name.clone()))
            .collect();
        let pair_classes = self.pairs.iter().map(|p| {
            let old = pre_board
                .iter()
                .find(|o| o.handle == p.handle)
                .expect("a matched pair addresses a standing board object");
            pair_class(old, &p.compiled, &new_labels)
        });
        let churn = [
            (!self.created.is_empty()).then_some(Class::Disruptive),
            (!self.removed.is_empty()).then_some(Class::Disruptive),
        ]
        .into_iter()
        .flatten();
        pair_classes.chain(churn).max().unwrap_or(Class::Hitless)
    }
}

/// A total verdict (`match.qnt` `MatchVerdict`): a plan, or a non-empty refusal set
/// (ADR-0013 §5 posture — never an empty refusal).
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum MatchVerdict {
    /// The re-association succeeded; here is the plan.
    Ok(MatchPlan),
    /// The re-association refused; here is why, by (family, container, label).
    Refused(BTreeSet<Ambiguity>),
}

// ---- the four-stage matching relation (match.qnt matchRelation) --------------

/// The accumulator threaded through the stages: `pairs` every binding so far,
/// `renamed` the pass-2 subset, `used` the bound board handles (each binds at most once).
#[derive(Clone, Default)]
struct MatchAcc {
    pairs: BTreeSet<MatchPair>,
    renamed: BTreeSet<MatchPair>,
    used: BTreeSet<Handle>,
}

/// The rename SOURCES: every declared `from` in the compiled set. Pass 1 excludes
/// board objects labelled by one of these when their config still disagrees
/// (`match.qnt` `exclusionSet`, decision 10 rule ii).
fn exclusion_set(compiled: &BTreeSet<MatchObject>) -> BTreeSet<ConstructName> {
    compiled.iter().filter_map(|c| c.from.clone()).collect()
}

fn is_paired(pairs: &BTreeSet<MatchPair>, c: &MatchObject) -> bool {
    pairs.iter().any(|p| &p.compiled == c)
}

/// The smallest handle among the candidates, or `None` — the deterministic tie-break
/// so a pure match never nondeterministically picks a candidate (`observed.qnt`
/// `pickMinId`; the parcel's min-observed-handle rule).
fn pick_min_handle<'a>(candidates: impl IntoIterator<Item = &'a BoardObject>) -> Option<Handle> {
    candidates.into_iter().map(|o| o.handle).min()
}

/// Stage 1 — anchor rung (decision 9). Bind each anchored compiled object to the
/// same-family board object with an equal anchor set (anchors are unique, so the
/// min-handle tie-break never actually chooses between two).
fn anchor_rung(
    board: &BTreeSet<BoardObject>,
    compiled: &BTreeSet<MatchObject>,
    acc: &mut MatchAcc,
) {
    for c in compiled.iter().filter(|c| !c.anchor.is_empty()) {
        let candidate = pick_min_handle(board.iter().filter(|o| {
            o.family == c.family && o.anchor == c.anchor && !acc.used.contains(&o.handle)
        }));
        if let Some(handle) = candidate {
            acc.pairs.insert(MatchPair {
                compiled: c.clone(),
                handle,
            });
            acc.used.insert(handle);
        }
    }
}

fn bind(acc: &mut MatchAcc, c: &MatchObject, handle: Handle) {
    acc.pairs.insert(MatchPair {
        compiled: c.clone(),
        handle,
    });
    acc.used.insert(handle);
}

/// Stage 1b — peer rung (design D1; matcher-unification). Bind each still-free
/// unanchored compiled object with a wired end to the unused unanchored board object
/// of its (family, container) observed wired to that end; a wired end holds one
/// object, so the min-handle tie-break never chooses between two (`match.qnt` `peerRung`).
fn peer_rung(board: &BTreeSet<BoardObject>, compiled: &BTreeSet<MatchObject>, acc: &mut MatchAcc) {
    let targets: Vec<&MatchObject> = compiled
        .iter()
        .filter(|c| c.anchor.is_empty() && c.peer.is_some() && !is_paired(&acc.pairs, c))
        .collect();
    for c in targets {
        let candidate = pick_min_handle(board.iter().filter(|o| {
            o.family == c.family
                && o.container == c.container
                && o.anchor.is_empty()
                && o.peer == c.peer
                && !acc.used.contains(&o.handle)
        }));
        if let Some(handle) = candidate {
            bind(acc, c, handle);
        }
    }
}

/// Stage 2 — label rung pass 1 (decision 10 rule ii). Bind each still-free unanchored
/// compiled object to the unused unanchored board object of its (family, container)
/// whose label equals its name. Interchangeable candidates (one config) bind by min
/// handle (design D2; matcher-unification); candidates whose configs differ are
/// deferred to the leftover rung's label collisions — EXCEPT a contested rename source
/// (labelled by some `from` AND config unequal to this claimant). Gating on config, not
/// a flat exclusion, is what lets the swap self-neutralize (see the module docs and
/// ADR-0015 decision 10).
fn label_pass1(
    board: &BTreeSet<BoardObject>,
    compiled: &BTreeSet<MatchObject>,
    exclusions: &BTreeSet<ConstructName>,
    acc: &mut MatchAcc,
) {
    // The model filters against the pass-entry accumulator, then the fold threads the
    // running one (`match.qnt` labelPass1); collecting the targets first snapshots
    // that entry state and frees `acc` for the binding mutation below.
    let targets: Vec<&MatchObject> = compiled
        .iter()
        .filter(|c| c.anchor.is_empty() && !is_paired(&acc.pairs, c))
        .collect();
    for c in targets {
        let candidates: Vec<&BoardObject> = board
            .iter()
            .filter(|o| {
                o.family == c.family
                    && o.container == c.container
                    && o.anchor.is_empty()
                    && o.label.as_ref() == Some(&c.name)
                    && !(o.label.as_ref().is_some_and(|l| exclusions.contains(l))
                        && o.config != c.config)
                    && !acc.used.contains(&o.handle)
            })
            .collect();
        let configs: BTreeSet<&ConfigFacet> = candidates.iter().map(|o| &o.config).collect();
        if configs.len() > 1 {
            continue;
        }
        if let Some(handle) = pick_min_handle(candidates) {
            bind(acc, c, handle);
        }
    }
}

/// Stage 3 — label rung pass 2, the rename widening (decision 10). Bind each
/// still-free unanchored compiled object carrying `from` to the unused unanchored
/// board object of its (family, container) whose label equals its `from`; record the
/// binding in `renamed`.
fn label_pass2(
    board: &BTreeSet<BoardObject>,
    compiled: &BTreeSet<MatchObject>,
    acc: &mut MatchAcc,
) {
    let targets: Vec<&MatchObject> = compiled
        .iter()
        .filter(|c| c.anchor.is_empty() && c.from.is_some() && !is_paired(&acc.pairs, c))
        .collect();
    for c in targets {
        let candidate = pick_min_handle(board.iter().filter(|o| {
            o.family == c.family
                && o.container == c.container
                && o.anchor.is_empty()
                && o.label == c.from
                && !acc.used.contains(&o.handle)
        }));
        if let Some(handle) = candidate {
            let pair = MatchPair {
                compiled: c.clone(),
                handle,
            };
            acc.pairs.insert(pair.clone());
            acc.renamed.insert(pair);
            acc.used.insert(handle);
        }
    }
}

// ---- stage 4: indiscernibility (decision 11; design D5; matcher-unification) ----

/// The unanchored compiled objects still unbound (`match.qnt` `leftoverAll`).
fn leftover_all<'a>(
    compiled: &'a BTreeSet<MatchObject>,
    acc: &'a MatchAcc,
) -> impl Iterator<Item = &'a MatchObject> {
    compiled
        .iter()
        .filter(move |c| c.anchor.is_empty() && !is_paired(&acc.pairs, c))
}

/// Label collisions: the unused rows of `c`'s (family, container) labelled with its
/// name, which pass 1 left because their configs differ (`match.qnt` `labelRows`).
fn label_rows<'a>(
    board: &'a BTreeSet<BoardObject>,
    acc: &'a MatchAcc,
    c: &'a MatchObject,
) -> impl Iterator<Item = &'a BoardObject> {
    board.iter().filter(move |o| {
        o.family == c.family
            && o.container == c.container
            && o.anchor.is_empty()
            && o.label.as_ref() == Some(&c.name)
            && !acc.used.contains(&o.handle)
    })
}

/// Config read-back narrows the collision first: a row of equal config collides on
/// the full key, so any one of them is sound (`match.qnt` `labelConfigRung`).
fn label_config_rung(
    board: &BTreeSet<BoardObject>,
    compiled: &BTreeSet<MatchObject>,
    acc: &mut MatchAcc,
) {
    let targets: Vec<MatchObject> = leftover_all(compiled, acc).cloned().collect();
    for c in &targets {
        let candidate = pick_min_handle(label_rows(board, acc, c).filter(|o| o.config == c.config));
        if let Some(handle) = candidate {
            bind(acc, c, handle);
        }
    }
}

/// The rows left differ in config: which one to repair is a guess. Counts the board
/// rows' configs only (`match.qnt` `labelRefusals`).
fn label_refusals(
    board: &BTreeSet<BoardObject>,
    compiled: &BTreeSet<MatchObject>,
    acc: &MatchAcc,
) -> BTreeSet<Ambiguity> {
    leftover_all(compiled, acc)
        .filter(|c| {
            label_rows(board, acc, c)
                .map(|o| &o.config)
                .collect::<BTreeSet<_>>()
                .len()
                > 1
        })
        .map(|c| Ambiguity {
            family: c.family,
            container: c.container.clone(),
            label: Some(c.name.clone()),
        })
        .collect()
}

/// The rows left share one config: interchangeable, bind by min handle (`match.qnt`
/// `labelFungibleRung`).
fn label_fungible_rung(
    board: &BTreeSet<BoardObject>,
    compiled: &BTreeSet<MatchObject>,
    acc: &mut MatchAcc,
) {
    let targets: Vec<MatchObject> = leftover_all(compiled, acc).cloned().collect();
    for c in &targets {
        if let Some(handle) = pick_min_handle(label_rows(board, acc, c)) {
            bind(acc, c, handle);
        }
    }
}

fn leftover_compiled<'a>(
    compiled: &'a BTreeSet<MatchObject>,
    acc: &'a MatchAcc,
    family: Family,
    container: &'a Container,
) -> impl Iterator<Item = &'a MatchObject> {
    leftover_all(compiled, acc).filter(move |c| c.family == family && &c.container == container)
}

fn leftover_observed<'a>(
    board: &'a BTreeSet<BoardObject>,
    acc: &'a MatchAcc,
    family: Family,
    container: &'a Container,
) -> impl Iterator<Item = &'a BoardObject> {
    board.iter().filter(move |o| {
        o.family == family
            && &o.container == container
            && o.anchor.is_empty()
            && !acc.used.contains(&o.handle)
    })
}

/// The (family, container) scopes with any unanchored compiled leftover — the only ones
/// a refusal or a leftover binding can concern (`match.qnt` `leftoverScopes`).
fn leftover_scopes(
    compiled: &BTreeSet<MatchObject>,
    acc: &MatchAcc,
) -> BTreeSet<(Family, Container)> {
    leftover_all(compiled, acc)
        .map(|c| (c.family, c.container.clone()))
        .collect()
}

/// Ambiguous (decision 11): two or more leftover board objects with a compiled object
/// wanting one whose configs (board AND compiled) are not all interchangeable — a guess
/// could rewire hardware. All-interchangeable admits any bijection; at most one of each
/// leaves a single choice (`match.qnt` `ambiguousScope`).
fn ambiguous_scope(
    board: &BTreeSet<BoardObject>,
    compiled: &BTreeSet<MatchObject>,
    acc: &MatchAcc,
    family: Family,
    container: &Container,
) -> bool {
    let leftover_compiled: Vec<_> = leftover_compiled(compiled, acc, family, container).collect();
    let leftover_observed: Vec<_> = leftover_observed(board, acc, family, container).collect();
    let configs: BTreeSet<&ConfigFacet> = leftover_compiled
        .iter()
        .map(|c| &c.config)
        .chain(leftover_observed.iter().map(|o| &o.config))
        .collect();
    // A scope is ambiguous only when a compiled construct wants a board object, two
    // or more of each remain, and their configs are not all interchangeable.
    if leftover_compiled.is_empty() || leftover_observed.is_empty() {
        return false;
    }
    if leftover_compiled.len() <= 1 && leftover_observed.len() <= 1 {
        return false;
    }
    configs.len() > 1
}

fn ambiguity_refusals(
    board: &BTreeSet<BoardObject>,
    compiled: &BTreeSet<MatchObject>,
    acc: &MatchAcc,
) -> BTreeSet<Ambiguity> {
    leftover_scopes(compiled, acc)
        .into_iter()
        .filter(|(f, k)| ambiguous_scope(board, compiled, acc, *f, k))
        .map(|(family, container)| Ambiguity {
            family,
            container,
            label: None,
        })
        .collect()
}

/// Remainder binding (only when no scope is ambiguous): bind each leftover compiled
/// object greedily to the min-handle unused unanchored board object of its (family,
/// container). Sound because the scope is not ambiguous, so any surviving choice is
/// observably equivalent (`match.qnt` `leftoverRung`).
fn leftover_rung(
    board: &BTreeSet<BoardObject>,
    compiled: &BTreeSet<MatchObject>,
    acc: &mut MatchAcc,
) {
    let targets: Vec<MatchObject> = leftover_all(compiled, acc).cloned().collect();
    for c in &targets {
        let candidate = pick_min_handle(leftover_observed(board, acc, c.family, &c.container));
        if let Some(handle) = candidate {
            bind(acc, c, handle);
        }
    }
}

/// The families that hold one row per construct by construction (`match.qnt`
/// `SINGLETON_FAMILIES`; design D4; matcher-unification), checked against the model
/// by the composite-key replay (bead dpaa2-controlplane-dla.3).
pub const SINGLETON_FAMILIES: [Family; 3] = [Family::Dprc, Family::Dpsw, Family::Dpdmux];

/// Stage 0 — a singleton-family construct whose (family, container, label) labels two
/// or more board rows refuses, configs unread: the duplicate is environment-made
/// (design D4; matcher-unification; `match.qnt` `duplicateRefusals`).
fn duplicate_refusals(
    board: &BTreeSet<BoardObject>,
    compiled: &BTreeSet<MatchObject>,
) -> BTreeSet<Ambiguity> {
    compiled
        .iter()
        .filter(|c| {
            SINGLETON_FAMILIES.contains(&c.family)
                && board
                    .iter()
                    .filter(|o| {
                        o.family == c.family
                            && o.container == c.container
                            && o.label.as_ref() == Some(&c.name)
                    })
                    .count()
                    > 1
        })
        .map(|c| Ambiguity {
            family: c.family,
            container: c.container.clone(),
            label: Some(c.name.clone()),
        })
        .collect()
}

/// The matching relation (ADR-0015 decisions 9-11; `match.qnt` `matchRelation`).
/// Total: [`MatchVerdict::Ok`] with a plan, or [`MatchVerdict::Refused`] with a
/// non-empty set. Runs the stages in order; on an ambiguous label collision or scope it
/// refuses before binding the rest, so a refusing converge computes no plan and mutates
/// nothing.
#[must_use]
pub fn match_board(
    board: &BTreeSet<BoardObject>,
    compiled: &BTreeSet<MatchObject>,
) -> MatchVerdict {
    let refusals = duplicate_refusals(board, compiled);
    if !refusals.is_empty() {
        return MatchVerdict::Refused(refusals);
    }
    let exclusions = exclusion_set(compiled);
    let mut acc = MatchAcc::default();
    anchor_rung(board, compiled, &mut acc);
    peer_rung(board, compiled, &mut acc);
    label_pass1(board, compiled, &exclusions, &mut acc);
    label_pass2(board, compiled, &mut acc);
    label_config_rung(board, compiled, &mut acc);

    let refusals = label_refusals(board, compiled, &acc);
    if !refusals.is_empty() {
        return MatchVerdict::Refused(refusals);
    }

    label_fungible_rung(board, compiled, &mut acc);
    let refusals = ambiguity_refusals(board, compiled, &acc);
    if !refusals.is_empty() {
        return MatchVerdict::Refused(refusals);
    }

    leftover_rung(board, compiled, &mut acc);
    let created: BTreeSet<MatchObject> = compiled
        .iter()
        .filter(|c| !is_paired(&acc.pairs, c))
        .cloned()
        .collect();
    let used = acc.used.clone();
    let removed: BTreeSet<Handle> = board
        .iter()
        .map(|o| o.handle)
        .filter(|h| !used.contains(h))
        .collect();
    MatchVerdict::Ok(MatchPlan {
        pairs: acc.pairs,
        renamed: acc.renamed,
        created,
        removed,
    })
}

// ---- the link-end projection (design D5; matcher-unification) ---------------
//
// The links and population passes resolve each planned link-end dpni to an observed
// row through the peer rung and the injective label pass above, never a pass-local
// label scan. One call resolves every end at once, so two ends never claim one row.

/// What a link-row resolution reads from the board (design D5; matcher-unification):
/// the dpni pool rows of each observed container holding a planned link end, keyed by
/// the planned container (an unobserved container is absent), and the observed peer of
/// every row the shell read a connection for.
#[derive(Clone, Debug, Default)]
pub struct LinkCensus {
    /// The dpni pool rows per observed container.
    pub rows: BTreeMap<Container, Vec<ObservedPoolObject>>,
    /// Each wired row's observed peer.
    pub wiring: BTreeMap<ObjectRef, ObjectRef>,
}

/// Each planned link-end dpni paired with the far end of its edge.
fn link_ends(plan: &CompiledPlan) -> Vec<(&PlannedObject, &PlannedObject)> {
    let find = |k: &ObjectKey| plan.objects.iter().find(|o| o.key() == k);
    plan.edges
        .iter()
        .filter_map(Edge::link_edge_dpnis)
        .filter_map(|(a, b)| Some((find(a)?, find(b)?)))
        .flat_map(|(a, b)| [(a, b), (b, a)])
        .collect()
}

/// The containers holding a planned link end — the ones a [`LinkCensus`] reads.
#[must_use]
pub fn link_containers(plan: &CompiledPlan) -> BTreeSet<Container> {
    link_ends(plan)
        .into_iter()
        .map(|(end, _)| end.container().clone())
        .collect()
}

/// The rows of `container` carrying the label of a link end planned there — the rows whose
/// connection a [`LinkCensus`] must read for the peer rung.
#[must_use]
pub fn link_claimable<'r>(
    plan: &CompiledPlan,
    container: &Container,
    rows: &'r [ObservedPoolObject],
) -> Vec<&'r ObservedPoolObject> {
    let labels: BTreeSet<&str> = link_ends(plan)
        .into_iter()
        .filter(|(end, _)| end.container() == container)
        .map(|(end, _)| end.label().as_str())
        .collect();
    rows.iter()
        .filter(|r| labels.contains(r.label.as_str()))
        .collect()
}

/// The twin's peer key for an observed handle: an end is keyed by its MC object.
fn peer_key(peer: ObjectRef) -> ConstructName {
    ConstructName::from(peer.to_string())
}

/// One container's claims, each a label and the far end it should be wired to, resolved
/// by [`peer_rung`] then [`label_pass1`] over the rows carrying a claimed label. Pool rows
/// carry no config read-back, so every row shares one facet and pass 1 binds by min handle.
fn claim_rows(
    container: &Container,
    claims: &[(&ConstructName, Option<ObjectRef>)],
    rows: &[ObservedPoolObject],
    wiring: &BTreeMap<ObjectRef, ObjectRef>,
) -> Vec<Option<ObjectRef>> {
    let labels: BTreeSet<&str> = claims.iter().map(|(label, _)| label.as_str()).collect();
    let board: BTreeSet<BoardObject> = rows
        .iter()
        .filter(|r| labels.contains(r.label.as_str()))
        .map(|r| BoardObject {
            family: Family::Dpni,
            handle: Handle::new(r.object.ordinal()),
            label: Some(ConstructName::from(r.label.as_str())),
            container: container.clone(),
            anchor: BTreeSet::new(),
            peer: wiring.get(&r.object).copied().map(peer_key),
            config: ConfigFacet::Anchored,
        })
        .collect();
    let compiled: BTreeSet<MatchObject> = (0u32..)
        .zip(claims)
        .map(|(row, (label, peer))| MatchObject {
            family: Family::Dpni,
            name: (*label).clone(),
            row,
            container: container.clone(),
            anchor: BTreeSet::new(),
            peer: peer.map(peer_key),
            config: ConfigFacet::Anchored,
            from: None,
        })
        .collect();
    let mut acc = MatchAcc::default();
    peer_rung(&board, &compiled, &mut acc);
    label_pass1(&board, &compiled, &BTreeSet::new(), &mut acc);
    let mut out = vec![None; claims.len()];
    for pair in acc.pairs {
        if let Some(slot) = usize::try_from(pair.compiled.row)
            .ok()
            .and_then(|i| out.get_mut(i))
        {
            *slot = Some(ObjectRef::new(Family::Dpni, pair.handle.into_inner()));
        }
    }
    out
}

/// Every container's ends claimed at once, each end's far peer given by `peer_of`.
fn claim_link_ends(
    ends: &[(&PlannedObject, &PlannedObject)],
    census: &LinkCensus,
    peer_of: impl Fn(&PlannedObject, &PlannedObject) -> Option<ObjectRef>,
) -> BTreeMap<ObjectKey, ObjectRef> {
    let mut out = BTreeMap::new();
    for (container, rows) in &census.rows {
        let here: Vec<_> = ends
            .iter()
            .filter(|(end, _)| end.container() == container)
            .collect();
        let claims: Vec<_> = here
            .iter()
            .map(|(end, far)| (end.label(), peer_of(end, far)))
            .collect();
        for ((end, _), row) in here
            .iter()
            .zip(claim_rows(container, &claims, rows, &census.wiring))
        {
            if let Some(row) = row {
                out.insert(end.key().clone(), row);
            }
        }
    }
    out
}

/// The observed row of each planned link-end dpni (design D5; matcher-unification; rows
/// 3, 4, 8, 9): a row wired to the end's far peer wins (the peer rung), else an unused row
/// carrying the link label by min handle, each row claimed once. The far peer is the far
/// end's label-only claim, so a forwarder's same-label rows pair with the members they are
/// wired to, and ends sharing a container stay a multiset of distinct rows. An end with no
/// entry is absent from the board, or its container is not observed.
#[must_use]
pub fn pair_link_ends(plan: &CompiledPlan, census: &LinkCensus) -> BTreeMap<ObjectKey, ObjectRef> {
    let ends = link_ends(plan);
    let label_only = claim_link_ends(&ends, census, |_, _| None);
    claim_link_ends(&ends, census, |end, far| {
        if end.container() == far.container() {
            None
        } else {
            label_only.get(far.key()).copied()
        }
    })
}

/// The observed row of each planned dpni in `ends`: the generic label pass scoped to the
/// rows of its container, each row claimed once (injective). Its two consumers are the
/// switch and demux fabric ends (design D5; matcher-unification; rows 6, 11) and the
/// population pass's port dpnis (its non-link-end rows). The port
/// index is not observable from the dpni side, so it is judged at dispatch. An end with no
/// entry is absent from the board, or its container is not in `rows`.
#[must_use]
pub fn pair_fabric_dpnis(
    ends: &[&PlannedObject],
    rows: &BTreeMap<Container, Vec<ObservedPoolObject>>,
) -> BTreeMap<ObjectKey, ObjectRef> {
    let mut out = BTreeMap::new();
    for (container, rows) in rows {
        let here: BTreeMap<&ObjectKey, &PlannedObject> = ends
            .iter()
            .filter(|end| end.container() == container)
            .map(|end| (end.key(), *end))
            .collect();
        let claims: Vec<_> = here.values().map(|end| (end.label(), None)).collect();
        for (key, row) in here
            .keys()
            .zip(claim_rows(container, &claims, rows, &BTreeMap::new()))
        {
            if let Some(row) = row {
                out.insert((*key).clone(), row);
            }
        }
    }
    out
}

/// Each [`Ambiguity`] a singleton-family match refused, beside the rows carrying its label.
pub type DuplicateRows = Vec<(Ambiguity, Vec<ObjectRef>)>;

/// The observed row of each planned dprc, dpsw, or dpdmux construct of `family` in
/// `container` (design D5; matcher-unification; rows 15, 16): [`match_board`] over the rows
/// carrying a planned label. A label on two or more rows refuses with the rows it names,
/// whatever their configs; an absent construct has no entry.
///
/// # Errors
/// The [`DuplicateRows`] the match refused.
pub fn pair_singletons(
    family: Family,
    container: &Container,
    labels: &[&ConstructName],
    rows: &[ObservedPoolObject],
) -> Result<BTreeMap<ConstructName, ObjectRef>, DuplicateRows> {
    let board: BTreeSet<BoardObject> = rows
        .iter()
        .filter(|r| labels.iter().any(|l| l.as_str() == r.label.as_str()))
        .map(|r| BoardObject {
            family,
            handle: Handle::new(r.object.ordinal()),
            label: Some(ConstructName::from(r.label.as_str())),
            container: container.clone(),
            anchor: BTreeSet::new(),
            peer: None,
            config: ConfigFacet::Anchored,
        })
        .collect();
    let compiled: BTreeSet<MatchObject> = labels
        .iter()
        .map(|l| MatchObject {
            family,
            name: (*l).clone(),
            row: 0,
            container: container.clone(),
            anchor: BTreeSet::new(),
            peer: None,
            config: ConfigFacet::Anchored,
            from: None,
        })
        .collect();
    let object = |handle: Handle| ObjectRef::new(family, handle.into_inner());
    match match_board(&board, &compiled) {
        MatchVerdict::Ok(plan) => Ok(plan
            .pairs
            .into_iter()
            .map(|p| (p.compiled.name, object(p.handle)))
            .collect()),
        MatchVerdict::Refused(refusals) => Err(refusals
            .into_iter()
            .map(|a| {
                let named = board
                    .iter()
                    .filter(|o| o.label == a.label)
                    .map(|o| object(o.handle))
                    .collect();
                (a, named)
            })
            .collect()),
    }
}

/// The observed child container of each planned tenant container:
/// [`pair_singletons`] over the root's observed children, so every pass resolving a
/// tenant takes this one verdict (design D5; matcher-unification; row 14).
///
/// # Errors
/// The [`DuplicateRows`] the match refused: a tenant label carried by two containers.
pub fn pair_tenant_containers(
    plan: &CompiledPlan,
    observed: &BTreeMap<DprcId, ObservedContainer>,
) -> Result<BTreeMap<ConstructName, DprcId>, DuplicateRows> {
    let labels: Vec<&ConstructName> = plan
        .objects
        .iter()
        .filter(|o| matches!(o.attributes(), Attributes::Dprc { .. }))
        .map(PlannedObject::label)
        .collect();
    let rows: Vec<ObservedPoolObject> = observed
        .iter()
        .map(|(id, c)| ObservedPoolObject {
            object: ObjectRef::new(Family::Dprc, id.into_inner()),
            label: c.label.as_str().into(),
            plugged: true,
            drawn: false,
        })
        .collect();
    let paired = pair_singletons(Family::Dprc, &Container::Root, &labels, &rows)?;
    Ok(paired
        .into_iter()
        .map(|(tenant, row)| (tenant, DprcId::new(row.ordinal())))
        .collect())
}

// ---- apply + converge (observed.qnt apply/converge) -------------------------

fn max_handle(board: &BTreeSet<BoardObject>) -> u32 {
    board
        .iter()
        .map(|o| o.handle.into_inner())
        .max()
        .unwrap_or(0)
}

/// The board after a converge (ADR-0015 decisions 9-10; `observed.qnt` `apply`): a
/// matched object relabelled to its construct name, its config and wire asserted, an
/// unmatched compiled object created fresh, an unmatched board object removed. Pure and
/// total; fresh handles are minted max+1 upward so two creates never collide — the
/// handle scheme is irrelevant to identity (decision 8), only distinctness matters.
#[must_use]
pub fn apply(board: &BTreeSet<BoardObject>, plan: &MatchPlan) -> BTreeSet<BoardObject> {
    let mut out: BTreeSet<BoardObject> = BTreeSet::new();
    for o in board {
        if plan.removed.contains(&o.handle) {
            continue;
        }
        if let Some(pair) = plan.pairs.iter().find(|p| p.handle == o.handle) {
            out.insert(BoardObject {
                label: Some(pair.compiled.name.clone()),
                config: pair.compiled.config.clone(),
                peer: pair.compiled.peer.clone(),
                ..o.clone()
            });
        } else {
            out.insert(o.clone());
        }
    }
    for (next, c) in (max_handle(board) + 1..).zip(&plan.created) {
        out.insert(BoardObject {
            family: c.family,
            handle: Handle::new(next),
            label: Some(c.name.clone()),
            container: c.container.clone(),
            anchor: c.anchor.clone(),
            peer: c.peer.clone(),
            config: c.config.clone(),
        });
    }
    out
}

/// Match then apply — a refused converge mutates nothing (`match.qnt` `converge`).
#[must_use]
pub fn converge(
    compiled: &BTreeSet<MatchObject>,
    board: &BTreeSet<BoardObject>,
) -> BTreeSet<BoardObject> {
    match match_board(board, compiled) {
        MatchVerdict::Ok(plan) => apply(board, &plan),
        MatchVerdict::Refused(_) => board.clone(),
    }
}

/// The headline disruption class of a converge (decision 12); a refused converge is
/// hitless (it changes nothing) (`match.qnt` `convergeClass`).
#[must_use]
pub fn converge_class(compiled: &BTreeSet<MatchObject>, board: &BTreeSet<BoardObject>) -> Class {
    match match_board(board, compiled) {
        MatchVerdict::Ok(plan) => plan.headline(board),
        MatchVerdict::Refused(_) => Class::Hitless,
    }
}

// ---- disruption classing (decision 12; observed.qnt pairClass) --------------

/// The class of one matched relabel/assert, given the object as it stood before
/// (`old`), the construct it now carries, and every name the plan writes (`new_labels`)
/// (ADR-0015 decision 12; `observed.qnt` `pairClass`):
///   - name unchanged ⇒ hitless (a config-only change is an attribute assert);
///   - old label `None` ⇒ hitless (a drift repair, decision 9 — no external name was
///     ever held);
///   - old label reclaimed elsewhere in the plan ⇒ hitless (the externally-held name
///     SET is unchanged, the name only moved — the swap and any name-cycle);
///   - otherwise ⇒ boundary (the old name leaves the externally-held set).
///
/// A relabel is never disruptive: it is `set-label`, decision 9's repair verb.
#[must_use]
pub fn pair_class(
    old: &BoardObject,
    compiled: &MatchObject,
    new_labels: &BTreeSet<ConstructName>,
) -> Class {
    match &old.label {
        Some(label) if *label == compiled.name => Class::Hitless,
        None => Class::Hitless,
        Some(label) if new_labels.contains(label) => Class::Hitless,
        Some(_) => Class::Boundary,
    }
}

#[cfg(test)]
mod tests {
    //! The directed runs of `models/intent/match.qnt`, transcribed by name onto real
    //! [`ConstructName`]s and [`DpmacId`] anchor sets (ADR-0015 decisions 9-12). The
    //! model's abstract unanchored `Dpni` objects become links, so their config facet
    //! is [`ConfigFacet::Link`] — two distinct ends stand in for the model's config
    //! `0`/`1`; anchored ports carry [`ConfigFacet::Anchored`], never compared.

    use super::*;

    fn name(s: &str) -> ConstructName {
        ConstructName::from(s)
    }

    fn anchor(dpmac: u32) -> BTreeSet<DpmacId> {
        BTreeSet::from([DpmacId::new(dpmac)])
    }

    /// A link config facet with a distinguishing far end (the near end is always the
    /// kernel); `variant` stands in for the model's abstract config int.
    fn link_config(variant: &str) -> ConfigFacet {
        ConfigFacet::Link {
            ends: (TenantName::from("kernel"), TenantName::from(variant)),
        }
    }

    fn observed(
        handle: u32,
        label: Option<&str>,
        anchor: BTreeSet<DpmacId>,
        config: ConfigFacet,
    ) -> BoardObject {
        BoardObject {
            family: Family::Dpni,
            handle: Handle::new(handle),
            label: label.map(name),
            container: Container::Root,
            anchor,
            peer: None,
            config,
        }
    }

    fn compiled(
        name_: &str,
        anchor: BTreeSet<DpmacId>,
        config: ConfigFacet,
        from: Option<&str>,
    ) -> MatchObject {
        MatchObject {
            family: Family::Dpni,
            name: name(name_),
            row: 0,
            container: Container::Root,
            anchor,
            peer: None,
            config,
            from: from.map(name),
        }
    }

    fn plan_of(board: &BTreeSet<BoardObject>, compiled: &BTreeSet<MatchObject>) -> MatchPlan {
        match match_board(board, compiled) {
            MatchVerdict::Ok(plan) => plan,
            MatchVerdict::Refused(rs) => panic!("expected a plan, refused: {rs:?}"),
        }
    }

    /// swapCorrect (decision 10): `wan0` and `e0` renamed to each other over a board
    /// carrying both labels yields exactly two cross-bound hitless relabels, never a
    /// create/destroy nor an attribute repair — each config travels with its object.
    #[test]
    fn swap_correct() {
        let board = BTreeSet::from([
            observed(10, Some("wan0"), BTreeSet::new(), link_config("a")),
            observed(20, Some("e0"), BTreeSet::new(), link_config("b")),
        ]);
        let compiled = BTreeSet::from([
            compiled("wan0", BTreeSet::new(), link_config("b"), Some("e0")),
            compiled("e0", BTreeSet::new(), link_config("a"), Some("wan0")),
        ]);
        let plan = plan_of(&board, &compiled);
        assert_eq!(plan.pairs.len(), 2);
        assert_eq!(
            plan.renamed, plan.pairs,
            "both bound through the rename rung"
        );
        assert!(plan.created.is_empty());
        assert!(plan.removed.is_empty());
        let wan0 = plan
            .pairs
            .iter()
            .find(|p| p.compiled.name == name("wan0"))
            .unwrap();
        let e0 = plan
            .pairs
            .iter()
            .find(|p| p.compiled.name == name("e0"))
            .unwrap();
        assert_eq!(wan0.handle, Handle::new(20), "new wan0 <- old e0's object");
        assert_eq!(e0.handle, Handle::new(10), "new e0 <- old wan0's object");
        assert_eq!(converge_class(&compiled, &board), Class::Hitless);
        assert_eq!(
            converge(&compiled, &board),
            BTreeSet::from([
                observed(20, Some("wan0"), BTreeSet::new(), link_config("b")),
                observed(10, Some("e0"), BTreeSet::new(), link_config("a")),
            ])
        );
    }

    /// A lone rename is boundary, not hitless: the old name leaves the externally-held
    /// set (decision 12).
    #[test]
    fn plain_rename_boundary() {
        let board = BTreeSet::from([observed(
            10,
            Some("wan0"),
            BTreeSet::new(),
            link_config("a"),
        )]);
        let compiled = BTreeSet::from([compiled(
            "e0",
            BTreeSet::new(),
            link_config("a"),
            Some("wan0"),
        )]);
        let plan = plan_of(&board, &compiled);
        assert_eq!(plan.renamed.len(), 1);
        assert!(plan.created.is_empty() && plan.removed.is_empty());
        assert_eq!(converge_class(&compiled, &board), Class::Boundary);
        assert_eq!(
            converge(&compiled, &board),
            BTreeSet::from([observed(10, Some("e0"), BTreeSet::new(), link_config("a"))])
        );
    }

    /// Anchor wins (decision 9): renaming an anchored port binds by dpmac regardless of
    /// name and consumes NO rename widening.
    #[test]
    fn anchored_rename_free() {
        let board = BTreeSet::from([observed(10, Some("wan0"), anchor(7), ConfigFacet::Anchored)]);
        let compiled = BTreeSet::from([compiled("e0", anchor(7), ConfigFacet::Anchored, None)]);
        let plan = plan_of(&board, &compiled);
        assert_eq!(plan.pairs.len(), 1);
        assert!(
            plan.renamed.is_empty(),
            "the anchor bound it, no rename consumed"
        );
        assert_eq!(
            converge(&compiled, &board),
            BTreeSet::from([observed(10, Some("e0"), anchor(7), ConfigFacet::Anchored)])
        );
    }

    /// Rewire, not rename (decision 9): moving the port to another dpmac changes the
    /// anchor, so the old dpni is removed and a fresh one created — disruptive.
    #[test]
    fn rewire_is_disruptive() {
        let board = BTreeSet::from([observed(10, Some("wan0"), anchor(7), ConfigFacet::Anchored)]);
        let compiled = BTreeSet::from([compiled("wan0", anchor(8), ConfigFacet::Anchored, None)]);
        let plan = plan_of(&board, &compiled);
        assert!(plan.pairs.is_empty());
        assert_eq!(plan.removed, BTreeSet::from([Handle::new(10)]));
        assert_eq!(plan.created, compiled);
        assert_eq!(converge_class(&compiled, &board), Class::Disruptive);
    }

    /// A single drifted unanchored label repairs hitlessly (decision 9): one candidate,
    /// no ambiguity, a set-label repair.
    #[test]
    fn drift_repair_hitless() {
        let board = BTreeSet::from([observed(10, None, BTreeSet::new(), link_config("a"))]);
        let compiled = BTreeSet::from([compiled("wan0", BTreeSet::new(), link_config("a"), None)]);
        assert_eq!(
            converge(&compiled, &board),
            BTreeSet::from([observed(
                10,
                Some("wan0"),
                BTreeSet::new(),
                link_config("a")
            )])
        );
        assert_eq!(converge_class(&compiled, &board), Class::Hitless);
    }

    /// Ambiguity refuses by name (decision 11): two unanchored objects, drifted labels,
    /// DIFFERENT configs, the intent names two — a guess could rewire, so the converge
    /// refuses and mutates nothing.
    #[test]
    fn ambiguity_refuses() {
        let board = BTreeSet::from([
            observed(10, None, BTreeSet::new(), link_config("a")),
            observed(20, None, BTreeSet::new(), link_config("b")),
        ]);
        let compiled = BTreeSet::from([
            compiled("l1", BTreeSet::new(), link_config("a"), None),
            compiled("l2", BTreeSet::new(), link_config("b"), None),
        ]);
        assert_eq!(
            match_board(&board, &compiled),
            MatchVerdict::Refused(BTreeSet::from([Ambiguity {
                family: Family::Dpni,
                container: Container::Root,
                label: None,
            }]))
        );
        assert_eq!(
            converge(&compiled, &board),
            board,
            "a refusal mutates nothing"
        );
    }

    /// Indiscernible-but-equal matches arbitrarily and soundly (decision 11): two
    /// unanchored objects, drifted labels, IDENTICAL config; a bijection, no refusal.
    #[test]
    fn indiscernible_arbitrary() {
        let board = BTreeSet::from([
            observed(10, None, BTreeSet::new(), link_config("a")),
            observed(20, None, BTreeSet::new(), link_config("a")),
        ]);
        let compiled = BTreeSet::from([
            compiled("l1", BTreeSet::new(), link_config("a"), None),
            compiled("l2", BTreeSet::new(), link_config("a"), None),
        ]);
        let plan = plan_of(&board, &compiled);
        assert_eq!(plan.pairs.len(), 2);
        assert!(plan.created.is_empty() && plan.removed.is_empty());
    }

    /// convergeIdempotent (decisions 9-11): the board is a fixpoint after one converge —
    /// a second converge is a no-op.
    #[test]
    fn converge_idempotent() {
        let board = BTreeSet::from([
            observed(10, Some("wan0"), BTreeSet::new(), link_config("a")),
            observed(20, Some("e0"), BTreeSet::new(), link_config("b")),
        ]);
        let compiled = BTreeSet::from([
            compiled("wan0", BTreeSet::new(), link_config("b"), Some("e0")),
            compiled("e0", BTreeSet::new(), link_config("a"), Some("wan0")),
        ]);
        let once = converge(&compiled, &board);
        assert_eq!(converge(&compiled, &once), once);
    }

    /// renameSelfNeutralizes (decision 10): after one converge under a rename, the same
    /// intent re-matches with an EMPTY rename set — the `from` is inert.
    #[test]
    fn rename_self_neutralizes() {
        let board = BTreeSet::from([
            observed(10, Some("wan0"), BTreeSet::new(), link_config("a")),
            observed(20, Some("e0"), BTreeSet::new(), link_config("b")),
        ]);
        let compiled = BTreeSet::from([
            compiled("wan0", BTreeSet::new(), link_config("b"), Some("e0")),
            compiled("e0", BTreeSet::new(), link_config("a"), Some("wan0")),
        ]);
        let converged = converge(&compiled, &board);
        match match_board(&converged, &compiled) {
            MatchVerdict::Ok(plan) => {
                assert!(plan.renamed.is_empty(), "the widening self-neutralized");
            }
            MatchVerdict::Refused(rs) => panic!("second match refused: {rs:?}"),
        }
    }

    /// A restricted-tenant config facet; `pool` is the public holder it draws inside,
    /// the empty [`TenantName`] standing for "no pool" (an unrestricted tenant).
    ///
    /// The matcher facet (decision 11; `match.qnt`) keeps its own `pool` field; it
    /// predates vocabulary-v2 and is not re-shaped here (that is match.qnt
    /// territory, a follow-up bead). The `Isolation::Restricted` payload is set to
    /// the same holder for consistency.
    fn tenant_config(max_cores: i64, pool: &str) -> ConfigFacet {
        ConfigFacet::Tenant {
            dataplane: Dataplane::UserspacePoll,
            max_cores,
            isolation: Isolation::Restricted {
                pool: TenantName::from(pool),
            },
            pool: TenantName::from(pool),
        }
    }

    fn tenant_board(handle: u32, label: Option<&str>, config: ConfigFacet) -> BoardObject {
        BoardObject {
            family: Family::Dprc,
            handle: Handle::new(handle),
            label: label.map(name),
            container: Container::Root,
            anchor: BTreeSet::new(),
            peer: None,
            config,
        }
    }

    fn tenant_compiled(name_: &str, config: ConfigFacet) -> MatchObject {
        MatchObject {
            family: Family::Dprc,
            name: name(name_),
            row: 0,
            container: Container::Root,
            anchor: BTreeSet::new(),
            peer: None,
            config,
            from: None,
        }
    }

    /// Decision 11 on the tenant facet: two drifted tenants differing ONLY in a Tenant
    /// facet field (here `pool`) are discernible, so naming two refuses rather than
    /// guess which drawer pools where — a guess could rewire hardware. An all-equal
    /// facet (empty-pool sentinel included) instead admits a bijection and a lone
    /// drifted candidate repairs hitlessly, pinning the Tenant facet as `Eq`-compared.
    #[test]
    fn tenant_facet_gates_pairing() {
        // Differ only in the pool field: discernible ⇒ refuse.
        let board = BTreeSet::from([
            tenant_board(10, None, tenant_config(2, "pubA")),
            tenant_board(20, None, tenant_config(2, "pubB")),
        ]);
        let compiled = BTreeSet::from([
            tenant_compiled("t1", tenant_config(2, "pubA")),
            tenant_compiled("t2", tenant_config(2, "pubB")),
        ]);
        assert_eq!(
            match_board(&board, &compiled),
            MatchVerdict::Refused(BTreeSet::from([Ambiguity {
                family: Family::Dprc,
                container: Container::Root,
                label: None,
            }]))
        );

        // Empty-pool sentinel, equal facet, one drifted candidate: a hitless drift
        // repair (no external name was ever held).
        let unpooled = tenant_config(2, "");
        let board = BTreeSet::from([tenant_board(10, None, unpooled.clone())]);
        let compiled = BTreeSet::from([tenant_compiled("t1", unpooled.clone())]);
        assert_eq!(converge_class(&compiled, &board), Class::Hitless);
        assert_eq!(
            converge(&compiled, &board),
            BTreeSet::from([tenant_board(10, Some("t1"), unpooled)])
        );
    }

    /// The board objects OUTSIDE the touched cone (`observed.qnt` `outsideCone`): those
    /// whose label is not a name the edit touches. A `None` label is the model's `""`,
    /// never in any cone, so a drifted object always stays outside.
    fn outside_cone(
        board: &BTreeSet<BoardObject>,
        touched: &BTreeSet<ConstructName>,
    ) -> BTreeSet<BoardObject> {
        board
            .iter()
            .filter(|o| o.label.as_ref().is_none_or(|l| !touched.contains(l)))
            .cloned()
            .collect()
    }

    /// The frame law (`match.qnt` `frameLaw`, ADR-0015 decision 12): the objects outside
    /// the touched cone are byte-identical across a converge.
    fn frame_law(
        pre: &BTreeSet<BoardObject>,
        post: &BTreeSet<BoardObject>,
        touched: &BTreeSet<ConstructName>,
    ) -> bool {
        outside_cone(pre, touched) == outside_cone(post, touched)
    }

    /// frameLawTest (`match.qnt`, decision 12): a config edit to `e0` over a two-object
    /// board leaves `wan0` byte-identical, while `e0` itself genuinely changes.
    ///
    /// The model flips an abstract config int on an ANCHORED object, but
    /// [`ConfigFacet::Anchored`] deliberately carries no attributes (the anchor decides
    /// identity, decision 9), so a config flip on an anchored object is invisible to the
    /// twin. The twin therefore runs the law on two UNANCHORED link-facet objects — the
    /// same substitution the 6.5 transcription made (the model's abstract unanchored
    /// `Dpni` objects become links) — where the config is real: `e0`'s link ends change.
    #[test]
    fn frame_law_holds_on_config_edit() {
        let base = BTreeSet::from([
            compiled("wan0", BTreeSet::new(), link_config("a"), None),
            compiled("e0", BTreeSet::new(), link_config("b"), None),
        ]);
        let pre = converge(&base, &BTreeSet::new());
        let edited = BTreeSet::from([
            compiled("wan0", BTreeSet::new(), link_config("a"), None),
            compiled("e0", BTreeSet::new(), link_config("c"), None), // config bumped on e0 only
        ]);
        let post = converge(&edited, &pre);
        assert!(
            frame_law(&pre, &post, &BTreeSet::from([name("e0")])),
            "wan0 untouched"
        );
        assert!(
            !frame_law(&pre, &post, &BTreeSet::new()),
            "e0 genuinely changed (cone non-empty)"
        );
        assert_eq!(converge_class(&edited, &pre), Class::Hitless);
    }

    /// addFrameTest (`match.qnt`, decision 8, the payoff of an ordinal-free matcher):
    /// adding `lan0` leaves `wan0` and `e0` byte-identical — an additive edit never
    /// renumbers or perturbs siblings, the whole point of matching without ordinals.
    #[test]
    fn additive_edit_leaves_siblings_intact() {
        let base = BTreeSet::from([
            compiled("wan0", anchor(7), ConfigFacet::Anchored, None),
            compiled("e0", anchor(8), ConfigFacet::Anchored, None),
        ]);
        let pre = converge(&base, &BTreeSet::new());
        let added = {
            let mut s = base.clone();
            s.insert(compiled("lan0", BTreeSet::new(), link_config("lan"), None));
            s
        };
        let post = converge(&added, &pre);
        assert!(frame_law(&pre, &post, &BTreeSet::from([name("lan0")])));
        assert_eq!(
            converge_class(&added, &pre),
            Class::Disruptive,
            "the create itself is disruptive"
        );
    }

    // ---- the collision arms (design D5; matcher-unification) ----
    // Rows of the construct `fab` in tenant container `t`, one per row of a
    // software-fabric forwarder, all labelled with the construct name.

    fn fab_row(handle: u32, peer: Option<&str>, variant: &str) -> BoardObject {
        BoardObject {
            family: Family::Dpni,
            handle: Handle::new(handle),
            label: Some(name("fab")),
            container: Container::Child(TenantName::from("t")),
            anchor: BTreeSet::new(),
            peer: peer.map(name),
            config: link_config(variant),
        }
    }

    fn fab_compiled(row: u32, peer: Option<&str>, variant: &str) -> MatchObject {
        MatchObject {
            family: Family::Dpni,
            name: name("fab"),
            row,
            container: Container::Child(TenantName::from("t")),
            anchor: BTreeSet::new(),
            peer: peer.map(name),
            config: link_config(variant),
            from: None,
        }
    }

    fn pair(compiled: MatchObject, handle: u32) -> MatchPair {
        MatchPair {
            compiled,
            handle: Handle::new(handle),
        }
    }

    /// peerSelectsTest (`match.qnt`): the peer rung beats the min-handle tie-break. Row
    /// 2 is wired to member m2, row 1 (the lesser handle) is unwired; the claimant wired
    /// to m2 takes row 2 and row 1 stays free for the other claim.
    #[test]
    fn peer_selects() {
        let board = BTreeSet::from([fab_row(1, None, "a"), fab_row(2, Some("m2"), "a")]);
        let compiled = BTreeSet::from([
            fab_compiled(0, Some("m1"), "a"),
            fab_compiled(1, Some("m2"), "a"),
        ]);
        assert_eq!(
            plan_of(&board, &compiled).pairs,
            BTreeSet::from([
                pair(fab_compiled(1, Some("m2"), "a"), 2),
                pair(fab_compiled(0, Some("m1"), "a"), 1),
            ])
        );
        let once = converge(&compiled, &board);
        assert_eq!(converge(&compiled, &once), once);
        assert!(plan_of(&once, &compiled).renamed.is_empty());
    }

    /// injectiveTraversalTest (`match.qnt`): two edges, two rows, no shared claim. Each
    /// row is wired to one member, handles in the opposite order to the rows; each
    /// claimant takes its own wire and the board is already converged.
    #[test]
    fn injective_traversal() {
        let board = BTreeSet::from([fab_row(1, Some("m2"), "a"), fab_row(2, Some("m1"), "a")]);
        let compiled = BTreeSet::from([
            fab_compiled(0, Some("m1"), "a"),
            fab_compiled(1, Some("m2"), "a"),
        ]);
        let plan = plan_of(&board, &compiled);
        assert_eq!(
            plan.pairs,
            BTreeSet::from([
                pair(fab_compiled(0, Some("m1"), "a"), 2),
                pair(fab_compiled(1, Some("m2"), "a"), 1),
            ])
        );
        let handles: BTreeSet<Handle> = plan.pairs.iter().map(|p| p.handle).collect();
        assert_eq!(handles.len(), plan.pairs.len(), "no row bound twice");
        assert_eq!(converge(&compiled, &board), board);
    }

    /// collisionConfigKeyTest (`match.qnt`): config read-back narrows a label collision —
    /// two unwired rows of differing config, two claimants of those configs; each takes
    /// the row of its config.
    #[test]
    fn collision_config_key() {
        let board = BTreeSet::from([fab_row(1, None, "a"), fab_row(2, None, "b")]);
        let compiled = BTreeSet::from([fab_compiled(0, None, "b"), fab_compiled(1, None, "a")]);
        assert_eq!(
            plan_of(&board, &compiled).pairs,
            BTreeSet::from([
                pair(fab_compiled(0, None, "b"), 2),
                pair(fab_compiled(1, None, "a"), 1),
            ])
        );
        let once = converge(&compiled, &board);
        assert_eq!(converge(&compiled, &once), once);
    }

    /// collisionFungibleTest (`match.qnt`; design D2; matcher-unification): two unwired
    /// rows of one config collide on the full key, so any injective assignment is sound —
    /// a config edit on the construct binds both, asserting the new config.
    #[test]
    fn collision_fungible() {
        let board = BTreeSet::from([fab_row(1, None, "a"), fab_row(2, None, "a")]);
        let compiled = BTreeSet::from([fab_compiled(0, None, "b"), fab_compiled(1, None, "b")]);
        let plan = plan_of(&board, &compiled);
        assert_eq!(plan.pairs.len(), 2);
        assert!(plan.created.is_empty() && plan.removed.is_empty());
        let once = converge(&compiled, &board);
        assert_eq!(converge(&compiled, &once), once);
        assert!(plan_of(&once, &compiled).renamed.is_empty());
    }

    /// collisionRefusesTest (`match.qnt`): two rows of one (family, container, label)
    /// whose configs differ, one claimant matching neither; repairing either is a guess,
    /// so the match refuses by name and the converge changes nothing.
    #[test]
    fn collision_refuses() {
        let board = BTreeSet::from([fab_row(1, None, "a"), fab_row(2, None, "b")]);
        let compiled = BTreeSet::from([fab_compiled(0, None, "c")]);
        assert_eq!(
            match_board(&board, &compiled),
            MatchVerdict::Refused(BTreeSet::from([Ambiguity {
                family: Family::Dpni,
                container: Container::Child(TenantName::from("t")),
                label: Some(name("fab")),
            }]))
        );
        assert_eq!(
            converge(&compiled, &board),
            board,
            "a refusal mutates nothing"
        );
    }

    /// duplicateSingletonRefusesTest (`match.qnt`; design D4; matcher-unification): two
    /// dpsw rows of one label, container, and config refuse where the dpni shape binds.
    #[test]
    fn duplicate_singleton_refuses() {
        let dpsw = |handle| BoardObject {
            family: Family::Dpsw,
            ..fab_row(handle, None, "a")
        };
        let board = BTreeSet::from([dpsw(1), dpsw(2)]);
        let compiled = BTreeSet::from([MatchObject {
            family: Family::Dpsw,
            ..fab_compiled(0, None, "a")
        }]);
        assert_eq!(
            match_board(&board, &compiled),
            MatchVerdict::Refused(BTreeSet::from([Ambiguity {
                family: Family::Dpsw,
                container: Container::Child(TenantName::from("t")),
                label: Some(name("fab")),
            }]))
        );
        assert_eq!(converge(&compiled, &board), board);
        assert_eq!(
            plan_of(&BTreeSet::from([dpsw(1)]), &compiled).pairs.len(),
            1
        );
    }

    /// labelFungibleRungTest (`match.qnt`; design D5; matcher-unification): rows of
    /// configs {a, a, b}, claimants of configs {b, c}. The config rung binds the b
    /// claimant to row 3; the rows left share config a, so the c claimant binds the min
    /// handle and the surplus row is removed.
    #[test]
    fn label_fungible_rung_binds_min_handle() {
        let board = BTreeSet::from([
            fab_row(1, None, "a"),
            fab_row(2, None, "a"),
            fab_row(3, None, "b"),
        ]);
        let compiled = BTreeSet::from([fab_compiled(0, None, "b"), fab_compiled(1, None, "c")]);
        let plan = plan_of(&board, &compiled);
        assert_eq!(
            plan.pairs,
            BTreeSet::from([
                pair(fab_compiled(0, None, "b"), 3),
                pair(fab_compiled(1, None, "c"), 1),
            ])
        );
        assert_eq!(plan.removed, BTreeSet::from([Handle::new(2)]));
        assert!(plan.created.is_empty());
    }

    /// renameBoundTest (`match.qnt`; ADR-0015 d17): `new` renamed from `old` over two
    /// dpsw rows labelled `old`. Stage 0 keys on the construct's name and stays silent;
    /// pass 2 binds the least handle and the surplus row is removed.
    #[test]
    fn rename_pass_binds_least_handle() {
        let dpsw = |handle| BoardObject {
            family: Family::Dpsw,
            ..observed(handle, Some("old"), BTreeSet::new(), link_config("a"))
        };
        let board = BTreeSet::from([dpsw(1), dpsw(2)]);
        let claimant = MatchObject {
            family: Family::Dpsw,
            ..compiled("new", BTreeSet::new(), link_config("a"), Some("old"))
        };
        let compiled = BTreeSet::from([claimant.clone()]);
        let plan = plan_of(&board, &compiled);
        assert_eq!(plan.renamed, BTreeSet::from([pair(claimant, 1)]));
        assert_eq!(plan.pairs, plan.renamed);
        assert_eq!(plan.removed, BTreeSet::from([Handle::new(2)]));
        assert_eq!(
            converge(&compiled, &board),
            BTreeSet::from([BoardObject {
                label: Some(name("new")),
                ..dpsw(1)
            }])
        );
    }

    // ---- the link-end projection (design D5; matcher-unification) ----

    fn pool_row(ordinal: u32, label: &str) -> ObservedPoolObject {
        ObservedPoolObject {
            object: ObjectRef::new(Family::Dpni, ordinal),
            label: label.into(),
            plugged: true,
            drawn: false,
        }
    }

    fn dpni(ordinal: u32) -> ObjectRef {
        ObjectRef::new(Family::Dpni, ordinal)
    }

    /// Rows 15, 16 (design D5; matcher-unification): a planned dpsw label on one row pairs
    /// with it, an absent one has no entry, and a label on two rows refuses naming both.
    #[test]
    fn singletons_pair_once_and_refuse_duplicates() {
        let dpsw = |ordinal, tag| ObservedPoolObject {
            object: ObjectRef::new(Family::Dpsw, ordinal),
            ..pool_row(ordinal, tag)
        };
        let (sw0, sw1) = (name("sw0"), name("sw1"));
        let rows = [dpsw(0, "sw0"), dpsw(1, "other")];
        assert_eq!(
            pair_singletons(Family::Dpsw, &Container::Root, &[&sw0, &sw1], &rows),
            Ok(BTreeMap::from([(
                sw0.clone(),
                ObjectRef::new(Family::Dpsw, 0)
            )]))
        );
        let rows = [dpsw(0, "sw0"), dpsw(3, "sw0")];
        assert_eq!(
            pair_singletons(Family::Dpsw, &Container::Root, &[&sw0], &rows),
            Err(vec![(
                Ambiguity {
                    family: Family::Dpsw,
                    container: Container::Root,
                    label: Some(sw0.clone()),
                },
                vec![
                    ObjectRef::new(Family::Dpsw, 0),
                    ObjectRef::new(Family::Dpsw, 3)
                ],
            )])
        );
    }

    fn claims_of(
        rows: &[ObservedPoolObject],
        wiring: &[(u32, u32)],
        claims: &[(&str, Option<u32>)],
    ) -> Vec<Option<ObjectRef>> {
        let labels: Vec<ConstructName> = claims.iter().map(|(l, _)| name(l)).collect();
        let claims: Vec<_> = labels
            .iter()
            .zip(claims)
            .map(|(l, (_, peer))| (l, peer.map(dpni)))
            .collect();
        let wiring = wiring.iter().map(|&(r, p)| (dpni(r), dpni(p))).collect();
        claim_rows(&Container::Root, &claims, rows, &wiring)
    }

    /// The peer rung picks the row wired to the far end over a lower-handle free row.
    #[test]
    fn wired_peer_beats_first_position_row() {
        let rows = [pool_row(1, "br"), pool_row(2, "br")];
        assert_eq!(
            claims_of(&rows, &[(2, 20)], &[("br", Some(20))]),
            vec![Some(dpni(2))]
        );
    }

    /// A row wired to another claim's far end is never taken by this claim.
    #[test]
    fn wired_to_other_is_not_stolen() {
        let rows = [pool_row(1, "br"), pool_row(2, "br")];
        assert_eq!(
            claims_of(&rows, &[(1, 20)], &[("br", Some(21)), ("br", Some(20))]),
            vec![Some(dpni(2)), Some(dpni(1))]
        );
    }

    /// Two claims over unwired rows take distinct rows; a claim left over gets none.
    #[test]
    fn double_resolution_is_injective() {
        let both = [pool_row(1, "br"), pool_row(2, "br")];
        let claims = [("br", Some(20)), ("br", Some(21))];
        assert_eq!(
            claims_of(&both, &[], &claims),
            vec![Some(dpni(1)), Some(dpni(2))]
        );
        assert_eq!(
            claims_of(&[pool_row(1, "br")], &[], &claims),
            vec![Some(dpni(1)), None]
        );
    }

    /// Ends sharing a container claim two distinct rows of the link-name multiset; a
    /// foreign-labelled row never counts.
    #[test]
    fn same_container_multiset_is_preserved() {
        let claims = [("wire", None), ("wire", None)];
        assert_eq!(
            claims_of(&[pool_row(9, "other")], &[], &claims),
            vec![None, None]
        );
        assert_eq!(
            claims_of(&[pool_row(9, "other"), pool_row(4, "wire")], &[], &claims),
            vec![Some(dpni(4)), None]
        );
        assert_eq!(
            claims_of(&[pool_row(4, "wire"), pool_row(7, "wire")], &[], &claims),
            vec![Some(dpni(4)), Some(dpni(7))]
        );
    }

    /// The forwarder's same-label rows pair with the members they are wired to across
    /// containers (rows 8, 9; bead dpaa2-controlplane-chn): a root row wired to member
    /// `b` stays `b`'s even at the lower handle, and member `a` takes the free row.
    #[test]
    fn forwarder_rows_pair_with_their_wired_members() {
        use crate::intent::refuse::compile;
        use crate::intent::{Fabric, Intent, Member, Switching, Tenant, kernel_tenant};
        let member = |n: &str| Tenant {
            name: n.into(),
            dataplane: Dataplane::UserspacePoll,
            max_cores: 4,
            isolation: Isolation::Isolated,
            renamed: None,
            priority: None,
        };
        let intent = Intent {
            tenants: vec![kernel_tenant(16), member("a"), member("b")],
            fabrics: vec![Fabric {
                name: "br".into(),
                switching: Switching::Software,
                forwarded_by: "kernel".into(),
                members: vec![Member::Tenant("a".into()), Member::Tenant("b".into())],
                mac_table_size: None,
                renamed: None,
            }],
            ..Intent::empty()
        };
        let plan = compile(&intent, &crate::testkit::ref_inventory(16))
            .expect("compiles")
            .plan;
        let child = |t: &str| Container::Child(TenantName::from(t));
        let census = LinkCensus {
            rows: BTreeMap::from([
                (Container::Root, vec![pool_row(1, "br"), pool_row(2, "br")]),
                (child("a"), vec![pool_row(10, "br")]),
                (child("b"), vec![pool_row(11, "br")]),
            ]),
            wiring: BTreeMap::from([(dpni(1), dpni(11)), (dpni(11), dpni(1))]),
        };
        assert_eq!(link_containers(&plan).len(), 3);
        let rows = pair_link_ends(&plan, &census);
        let root_end_of = |t: &str| {
            link_ends(&plan)
                .into_iter()
                .find(|(end, far)| {
                    end.container() == &Container::Root && far.key().tenant.as_str() == t
                })
                .map(|(end, _)| end.key().clone())
                .expect("a root end per member")
        };
        assert_eq!(rows.get(&root_end_of("b")), Some(&dpni(1)));
        assert_eq!(rows.get(&root_end_of("a")), Some(&dpni(2)));
        assert_eq!(rows.len(), 4, "every end resolves to its own row");
    }
}
