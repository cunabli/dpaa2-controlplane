//! The composite-key replay CI rung (design D3; matcher-unification): every committed
//! `editsKeySweep*` trace (frozen from the extended `models/intent/edits.qnt` by
//! `pnpm model:freeze-edits-keys`) reaches the rows the operator TOML cannot spell —
//! the objects of a multi-valued construct, rows wired to members, rows moved into a
//! tenant container — so this leg skips the parser that `intent_edit_replay.rs` round-trips
//! through and drives the decoded intent straight into the Rust matcher.
//!
//! At each `converge`→`perturb` transition the verdict is re-derived twin-side: the Rust
//! [`match_board`] runs on the decoded pre-state, and its plan must bind injectively, only
//! within a container, and every row observed on a claimed wire to the claimant of that
//! wire (the peer rung). [`converge_match`] must then reproduce the model's frozen board
//! up to handle renaming (a refused verdict must leave the board as it stood). At each
//! synced state the identity laws hold, plus injectivity (`edits.qnt` `identityLaws`); a
//! re-match may refuse only while the board carries a single-valued family duplicate.
//!
//! Handles are compared out (ADR-0015 decision 8; design D2; matcher-unification): any
//! sound bijection over interchangeable rows is the relation, and the model folds its
//! claimants in Quint's set order while the twin folds them in `BTreeSet` order, so the
//! two may seat the same rows on different handles. The board diff is therefore a
//! multiset over (label, container, peer, config, anchor). Because `apply` rewrites every
//! bound row's observables from its claimant, that multiset cannot see which claimant
//! took which row; the peer-rung check above is what pins that choice.

use std::collections::BTreeSet;

use dpaa2_api::core::family::Family;
use dpaa2_api::core::model::DpmacId;
use dpaa2_api::core::types::ConstructName;
use dpaa2_api::intent::compiled::Container;
use dpaa2_api::plan::matcher::{
    BoardObject, ConfigFacet, MatchObject, MatchPlan, MatchVerdict, converge as converge_match,
    match_board,
};
use dpaa2_verify::intent::edits_itf::{EditState, Phase, parse_edits_trace};

/// Every committed composite-key trace under `models/traces/intent/`.
const TRACES: &[&str] = &[
    "editsKeySweep1",
    "editsKeySweep2",
    "editsKeySweep3",
    "editsDupSweep1",
];

fn load(file: &str) -> String {
    let path = format!(
        "{}/../../models/traces/intent/{file}.itf.json",
        env!("CARGO_MANIFEST_DIR")
    );
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {path}: {e}"))
}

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

/// Injective, container-scoped, and wire-faithful (`match.qnt` `matchInjective`; the
/// scoped rungs; `peerRung`): no row bound twice, every unanchored pair binds a board row
/// of its own container, and a row observed on a wire exactly one claimant of its
/// (family, container) holds binds that claimant.
fn sound_plan(
    board: &BTreeSet<BoardObject>,
    compiled: &BTreeSet<MatchObject>,
    plan: &MatchPlan,
) -> Result<(), String> {
    let handles: BTreeSet<_> = plan.pairs.iter().map(|p| p.handle).collect();
    let rows: BTreeSet<&MatchObject> = plan.pairs.iter().map(|p| &p.compiled).collect();
    if handles.len() != plan.pairs.len() || rows.len() != plan.pairs.len() {
        return Err("a row bound twice".to_owned());
    }
    for p in plan.pairs.iter().filter(|p| p.compiled.anchor.is_empty()) {
        let o = board
            .iter()
            .find(|o| o.handle == p.handle)
            .ok_or("a pair addresses no board row")?;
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
                "the row on wire {:?} did not bind its claimant",
                o.peer
            ));
        }
    }
    Ok(())
}

/// One board row's observables: label, container, peer, config, anchor.
type Observables = (
    Option<ConstructName>,
    Container,
    Option<ConstructName>,
    ConfigFacet,
    BTreeSet<DpmacId>,
);

/// The board as a multiset of its observables, handles compared out.
fn observables(board: &BTreeSet<BoardObject>) -> Vec<Observables> {
    let mut v: Vec<_> = board
        .iter()
        .map(|o| {
            (
                o.label.clone(),
                o.container.clone(),
                o.peer.clone(),
                o.config.clone(),
                o.anchor.clone(),
            )
        })
        .collect();
    v.sort();
    v
}

/// Two board rows of one dprc, dpsw, or dpdmux share a (container, label): the
/// environment-made duplicate the match refuses (`edits.qnt` `boardDuplicate`;
/// design D4; matcher-unification).
fn board_duplicate(board: &BTreeSet<BoardObject>) -> bool {
    board.iter().any(|a| {
        [Family::Dprc, Family::Dpsw, Family::Dpdmux].contains(&a.family)
            && board.iter().any(|b| {
                a.handle != b.handle
                    && a.family == b.family
                    && a.container == b.container
                    && a.label == b.label
                    && a.label.is_some()
            })
    })
}

/// The identity laws at a synced state, the verdict re-derived on the decoded state.
fn assert_laws(file: &str, i: usize, s: &EditState) {
    let once = converge_match(&s.intent, &s.board);
    assert_eq!(
        converge_match(&s.intent, &once),
        once,
        "{file} state {i}: convergeIdempotent"
    );
    assert_eq!(
        outside_cone(&s.pre_board, &s.touched),
        outside_cone(&s.board, &s.touched),
        "{file} state {i}: frameLaw over cone {:?}",
        s.touched
    );
    match match_board(&once, &s.intent) {
        MatchVerdict::Ok(plan) => {
            assert!(
                plan.renamed.is_empty(),
                "{file} state {i}: renameSelfNeutralizes"
            );
            if let Err(e) = sound_plan(&once, &s.intent, &plan) {
                panic!("{file} state {i}: matchInjective: {e}");
            }
        }
        MatchVerdict::Refused(rs) => assert!(
            board_duplicate(&once),
            "{file} state {i}: re-match refused off a duplicate: {rs:?}"
        ),
    }
}

#[test]
fn key_traces_replay_green() {
    for file in TRACES {
        let states = parse_edits_trace(&load(file)).unwrap_or_else(|e| panic!("{file}: {e}"));
        assert!(states.len() >= 3, "{file}: a trace with no transitions");

        for (i, pair) in states.windows(2).enumerate() {
            let (pre, post) = (&pair[0], &pair[1]);
            if pre.phase == Phase::Perturb {
                assert_laws(file, i, pre);
                continue;
            }
            match match_board(&pre.board, &pre.intent) {
                MatchVerdict::Ok(plan) => {
                    if let Err(e) = sound_plan(&pre.board, &pre.intent, &plan) {
                        panic!("{file} state {i}: {e}");
                    }
                }
                MatchVerdict::Refused(_) => assert_eq!(
                    pre.board, post.board,
                    "{file} state {i}: the twin refused where the model converged"
                ),
            }
            assert_eq!(
                observables(&converge_match(&pre.intent, &pre.board)),
                observables(&post.board),
                "{file} state {i}: Rust converge diverges from the model's frozen board"
            );
        }

        if let Some(last) = states.last()
            && last.phase == Phase::Perturb
        {
            assert_laws(file, states.len() - 1, last);
        }
    }
}

/// The traces reach the grown key: some intent owns a construct with two objects, some
/// row is wired, some row lives in a tenant container, and some row's wire drifted from
/// every row of its construct (`edits.qnt` `wPeerDrift`), and some board carries a single-valued
/// family duplicate (`edits.qnt` `wBoardDuplicate`) — so the leg is not vacuous.
#[test]
fn key_traces_reach_the_grown_key() {
    let states: Vec<EditState> = TRACES
        .iter()
        .flat_map(|f| parse_edits_trace(&load(f)).unwrap_or_else(|e| panic!("{f}: {e}")))
        .collect();
    let siblings = states.iter().any(has_siblings);
    let wired = states.iter().any(has_wired_object);
    let tenant = states.iter().any(has_tenant_object);
    let drifted = states.iter().any(has_drifted_wire);
    assert!(siblings, "no trace reaches a construct with two objects");
    assert!(drifted, "no trace reaches a drifted wire");
    assert!(wired, "no trace reaches a wired row");
    assert!(tenant, "no trace reaches a tenant container");
    assert!(
        states.iter().any(|s| board_duplicate(&s.board)),
        "no trace reaches a single-valued family duplicate"
    );
}

/// Some intent owns a construct with two objects.
fn has_siblings(s: &EditState) -> bool {
    s.intent
        .iter()
        .any(|a| s.intent.iter().any(|b| a.name == b.name && a.row != b.row))
}

/// Some board object is wired.
fn has_wired_object(s: &EditState) -> bool {
    s.board.iter().any(|o| o.peer.is_some())
}

/// Some board object lives in a tenant container.
fn has_tenant_object(s: &EditState) -> bool {
    s.board.iter().any(|o| o.container != Container::Root)
}

/// Some board object's wire drifted from every object of its construct.
fn has_drifted_wire(s: &EditState) -> bool {
    s.board.iter().any(|o| {
        let rows = || {
            s.intent
                .iter()
                .filter(|c| Some(&c.name) == o.label.as_ref() && c.container == o.container)
        };
        rows().next().is_some() && rows().all(|c| c.peer != o.peer)
    })
}

/// Every verdict arm `key_traces_replay_green` accepts is exercised by some frozen
/// window, so a re-freeze that loses an arm fails here rather than replaying vacuously
/// (bead dpaa2-controlplane-a9a): at a converge window a plan, a plan through the
/// rename pass (`match.qnt` `labelPass2`), and a refusal; at a synced state a re-match
/// plan and a re-match refusal on a standing duplicate.
#[test]
fn key_traces_reach_every_verdict_arm() {
    let (mut plan, mut renamed, mut refused, mut synced_plan, mut synced_refused) =
        (false, false, false, false, false);
    for file in TRACES {
        let states = parse_edits_trace(&load(file)).unwrap_or_else(|e| panic!("{file}: {e}"));
        let arms = verdict_arms(&states);
        plan |= arms.0;
        renamed |= arms.1;
        refused |= arms.2;
        synced_plan |= arms.3;
        synced_refused |= arms.4;
    }
    assert!(plan, "no converge window binds a plan");
    assert!(renamed, "no converge window binds through the rename pass");
    assert!(refused, "no converge window refuses");
    assert!(synced_plan, "no synced state re-matches to a plan");
    assert!(synced_refused, "no synced state re-match refuses");
}

/// The verdict arms one trace's windows exercise: plan, renamed, refused, synced plan,
/// synced refused.
fn verdict_arms(states: &[EditState]) -> (bool, bool, bool, bool, bool) {
    let (mut plan, mut renamed, mut refused, mut synced_plan, mut synced_refused) =
        (false, false, false, false, false);
    let judged =
        states.len() - usize::from(states.last().map(|s| s.phase) == Some(Phase::Converge));
    for s in &states[..judged] {
        let verdict = match_board(&s.board, &s.intent);
        let ok = matches!(verdict, MatchVerdict::Ok(_));
        if s.phase == Phase::Perturb {
            synced_plan |= ok;
            synced_refused |= !ok;
            continue;
        }
        plan |= ok;
        refused |= !ok;
        renamed |= matches!(verdict, MatchVerdict::Ok(p) if !p.renamed.is_empty());
    }
    (plan, renamed, refused, synced_plan, synced_refused)
}

/// The predicates one trace reaches on its own, named as in `EXPECTED_REACH`.
fn reach(file: &str) -> BTreeSet<&'static str> {
    let states = parse_edits_trace(&load(file)).unwrap_or_else(|e| panic!("{file}: {e}"));
    let (plan, renamed, refused, synced_plan, synced_refused) = verdict_arms(&states);
    [
        ("siblings", states.iter().any(has_siblings)),
        ("wired", states.iter().any(has_wired_object)),
        ("tenant", states.iter().any(has_tenant_object)),
        ("drifted", states.iter().any(has_drifted_wire)),
        (
            "duplicate",
            states.iter().any(|s| board_duplicate(&s.board)),
        ),
        ("plan", plan),
        ("renamed", renamed),
        ("refused", refused),
        ("synced_plan", synced_plan),
        ("synced_refused", synced_refused),
    ]
    .into_iter()
    .filter_map(|(name, reached)| reached.then_some(name))
    .collect()
}

/// What each trace must reach on its own, so one re-frozen trace going thin fails by
/// name even while the corpus still reaches everything (bead dpaa2-controlplane-qhb).
const EXPECTED_REACH: &[(&str, &[&str])] = &[
    (
        "editsKeySweep1",
        &[
            "duplicate",
            "plan",
            "refused",
            "siblings",
            "synced_plan",
            "synced_refused",
            "wired",
        ],
    ),
    (
        "editsKeySweep2",
        &[
            "duplicate",
            "plan",
            "refused",
            "synced_plan",
            "synced_refused",
            "tenant",
        ],
    ),
    (
        "editsKeySweep3",
        &[
            "drifted",
            "plan",
            "renamed",
            "siblings",
            "synced_plan",
            "tenant",
            "wired",
        ],
    ),
    (
        "editsDupSweep1",
        &[
            "duplicate",
            "plan",
            "refused",
            "synced_plan",
            "synced_refused",
            "tenant",
        ],
    ),
];

#[test]
fn each_key_trace_keeps_its_reach() {
    for (file, expected) in EXPECTED_REACH {
        let reached = reach(file);
        for predicate in *expected {
            assert!(
                reached.contains(predicate),
                "{file} no longer reaches {predicate}"
            );
        }
    }
}
