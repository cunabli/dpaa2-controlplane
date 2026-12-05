//! Reader for frozen edit-alphabet ITF traces (`models/traces/intent/editsSweep*.itf.json`,
//! emitted by `models/intent/edits.qnt` under `--invariant=identityLaws`).
//!
//! The edit machine (`edits.qnt`) strictly alternates a *perturb* phase (a synced
//! state, an intent edit or a board drift) with a *converge* phase (the plan applied),
//! carrying five vars — `intent`, `board`, `phase`, `touched`, `preBoard`. This reader
//! reduces each frozen state to the same value world the Rust matcher speaks
//! ([`MatchObject`]/[`BoardObject`], `matcher.rs`), so `intent_edit_replay.rs` can drive
//! the model's own converge through the Rust converge and diff the board, and re-check
//! the four identity laws at every synced state.
//!
//! Facet mapping (both sides MUST agree byte-for-byte with the intent projection the
//! replay renders through the config parser, `intent_edit_replay.rs`):
//! - **Anchor non-empty ⇒ [`ConfigFacet::Anchored`]**, the model's config int DISCARDED.
//!   The model's `apply` mutates an anchored object's config, but the Rust facet
//!   deliberately carries none (the anchor decides identity, ADR-0015 decision 9 —
//!   see `matcher.rs` `ConfigFacet` docs). That anchored-config repair is therefore
//!   invisible to this diff: both the intent projection and the board decode read
//!   [`ConfigFacet::Anchored`] whatever the int, so the two always compare equal. A
//!   documented ceiling, not fixed here.
//! - **Anchor empty ⇒ [`ConfigFacet::Link`]** with ends `(kernel, cfg<int>)`, whatever the
//!   family (dpni, dpsw, or dpdmux). The facet carries the model's config number, so equal
//!   numbers compare equal and different numbers compare unequal; it does not claim the
//!   object is a link. The ends keep the SAME "a then b" order the intent projection uses
//!   (`interface_a` = kernel, `interface_b` = cfgN). One flipped tuple diffs every state, so
//!   the order is pinned here.
//!
//! The model spells `from` and `label` as a bare `str`; `""` decodes to `None`, matching
//! the neutral `renamed`/`label` slots (`intent_itf.rs` `opt_name` idiom). `row`,
//! `container` (`""` ⇒ [`Container::Root`]) and `peer` (`""` ⇒ `None`) decode the same
//! way; every state carries all three keys, and a missing key is a decode error.

use std::collections::BTreeSet;

use serde_json::Value;

use dpaa2_api::core::family::Family;
use dpaa2_api::core::model::DpmacId;
use dpaa2_api::core::types::{ConstructName, TenantName};
use dpaa2_api::intent::KERNEL;
use dpaa2_api::intent::compiled::Container;
use dpaa2_api::plan::matcher::{BoardObject, ConfigFacet, Handle, MatchObject, MatchPlan};

use crate::intent::intent_itf::{cname, opt_name};
use crate::itf::{family_of_tag, field, int64, num, set_items, tag, text};

/// Which phase a frozen state sits in (`edits.qnt` `phase`): a synced `Perturb` state
/// (the four laws hold) or a `Converge` state (whose transition to the next `Perturb`
/// is one `convergeStep`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Phase {
    /// A synced state — the board is a fixpoint of the current intent.
    Perturb,
    /// A perturbed state awaiting the converge that returns it to synced.
    Converge,
}

/// One frozen edit-machine state, decoded into the Rust matcher's value world.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct EditState {
    /// The compiled intent objects the matcher re-associates.
    pub intent: BTreeSet<MatchObject>,
    /// The board a prior converge left.
    pub board: BTreeSet<BoardObject>,
    /// Synced or perturbed.
    pub phase: Phase,
    /// The construct names the last perturbation touched — the frame law's cone.
    pub touched: BTreeSet<ConstructName>,
    /// The board before the last perturbation — the frame law's `pre`.
    pub pre_board: BTreeSet<BoardObject>,
}

/// The [`Family`] whose ITF constructor tag this is (`edits.qnt` mints dpni, dpsw, and
/// dpdmux; the decode stays family-general like `intent_itf.rs`, the shared
/// [`crate::itf::family_of_tag`] scan).
fn family(v: &Value) -> Result<Family, String> {
    let t = tag(v)?;
    family_of_tag(t).ok_or_else(|| format!("unknown family tag `{t}`"))
}

/// A model `Set[int]` anchor as the matcher's [`DpmacId`] set (`observed.qnt` `anchor`).
fn anchor(v: &Value) -> Result<BTreeSet<DpmacId>, String> {
    set_items(v)?
        .iter()
        .map(|e| Ok(DpmacId::new(num(e)?)))
        .collect()
}

/// The config facet from the anchor emptiness and the model's config int, branching on
/// anchor-emptiness FIRST (the facet mapping in the module docs): anchored ⇒
/// [`ConfigFacet::Anchored`] (int discarded); unanchored, of any family ⇒
/// [`ConfigFacet::Link`] with ends `(kernel, cfgN)`, a carrier of the config number.
fn facet(anchor: &BTreeSet<DpmacId>, config: &Value) -> Result<ConfigFacet, String> {
    if anchor.is_empty() {
        let n = int64(config)?;
        Ok(ConfigFacet::Link {
            ends: (
                TenantName::from(KERNEL),
                TenantName::from(format!("cfg{n}")),
            ),
        })
    } else {
        Ok(ConfigFacet::Anchored)
    }
}

fn row(v: &Value) -> Result<u32, String> {
    num(field(v, "row")?)
}

fn container(v: &Value) -> Result<Container, String> {
    let k: Option<TenantName> = opt_name(field(v, "container")?)?;
    Ok(k.map_or(Container::Root, Container::Child))
}

fn peer(v: &Value) -> Result<Option<ConstructName>, String> {
    opt_name(field(v, "peer")?)
}

/// One `intent` element (`edits.qnt` `CompiledObject`) as a [`MatchObject`].
fn intent_obj(v: &Value) -> Result<MatchObject, String> {
    let anchor = anchor(field(v, "anchor")?)?;
    let config = facet(&anchor, field(v, "config")?)?;
    Ok(MatchObject {
        family: family(field(v, "family")?)?,
        name: cname(field(v, "name")?)?,
        row: row(v)?,
        container: container(v)?,
        anchor,
        peer: peer(v)?,
        config,
        from: opt_name(field(v, "from")?)?,
    })
}

/// One `board` element (`edits.qnt` `Observed`) as a [`BoardObject`].
fn board_obj(v: &Value) -> Result<BoardObject, String> {
    let anchor = anchor(field(v, "anchor")?)?;
    let config = facet(&anchor, field(v, "config")?)?;
    Ok(BoardObject {
        family: family(field(v, "family")?)?,
        handle: Handle::new(num(field(v, "id")?)?),
        label: opt_name(field(v, "label")?)?,
        container: container(v)?,
        anchor,
        peer: peer(v)?,
        config,
    })
}

fn board(v: &Value) -> Result<BTreeSet<BoardObject>, String> {
    set_items(v)?.iter().map(board_obj).collect()
}

fn phase(v: &Value) -> Result<Phase, String> {
    match text(v)?.as_str() {
        "perturb" => Ok(Phase::Perturb),
        "converge" => Ok(Phase::Converge),
        other => Err(format!("unknown phase `{other}`")),
    }
}

fn edit_state(state: &Value) -> Result<EditState, String> {
    Ok(EditState {
        intent: set_items(field(state, "intent")?)?
            .iter()
            .map(intent_obj)
            .collect::<Result<_, _>>()?,
        board: board(field(state, "board")?)?,
        phase: phase(field(state, "phase")?)?,
        touched: set_items(field(state, "touched")?)?
            .iter()
            .map(cname)
            .collect::<Result<_, _>>()?,
        pre_board: board(field(state, "preBoard")?)?,
    })
}

/// Parses a frozen edit-alphabet trace into its per-state [`EditState`]s.
///
/// # Errors
///
/// Returns a description of the first structural mismatch — a trace not produced by
/// `models/intent/edits.qnt` (missing `intent`/`board`/`phase`/`touched`/`preBoard`
/// vars, or a tag/shape the mapping layer does not recognise).
pub fn parse_edits_trace(json: &str) -> Result<Vec<EditState>, String> {
    let root: Value = serde_json::from_str(json).map_err(|e| e.to_string())?;
    field(&root, "states")?
        .as_array()
        .ok_or("trace has no states")?
        .iter()
        .map(edit_state)
        .collect()
}

/// Injective, container-scoped, and wire-faithful (`match.qnt` `matchInjective`; the
/// scoped rungs; `peerRung`): no board object bound twice, every unanchored pair binds a
/// board object of its own container, and an object observed on a wire exactly one
/// claimant of its (family, container) holds binds that claimant.
///
/// # Errors
///
/// Returns which of the three laws the plan breaks.
pub fn sound_plan(
    board: &BTreeSet<BoardObject>,
    compiled: &BTreeSet<MatchObject>,
    plan: &MatchPlan,
) -> Result<(), String> {
    let handles: BTreeSet<_> = plan.pairs.iter().map(|p| p.handle).collect();
    let bound: BTreeSet<&MatchObject> = plan.pairs.iter().map(|p| &p.compiled).collect();
    if handles.len() != plan.pairs.len() || bound.len() != plan.pairs.len() {
        return Err("a board object bound twice".to_owned());
    }
    for p in plan.pairs.iter().filter(|p| p.compiled.anchor.is_empty()) {
        let o = board
            .iter()
            .find(|o| o.handle == p.handle)
            .ok_or("a pair addresses no board object")?;
        if o.container != p.compiled.container {
            return Err(format!("{:?} bound across containers", p.compiled.name));
        }
    }
    for o in board
        .iter()
        .filter(|o| o.anchor.is_empty() && o.peer.is_some())
    {
        let claimants: Vec<&MatchObject> = compiled
            .iter()
            .filter(|c| {
                c.anchor.is_empty()
                    && c.family == o.family
                    && c.container == o.container
                    && c.peer == o.peer
            })
            .collect();
        let [claimant] = claimants.as_slice() else {
            continue;
        };
        if !plan
            .pairs
            .iter()
            .any(|p| p.handle == o.handle && &&p.compiled == claimant)
        {
            return Err(format!(
                "the object on wire {:?} did not bind its claimant",
                o.peer
            ));
        }
    }
    Ok(())
}
