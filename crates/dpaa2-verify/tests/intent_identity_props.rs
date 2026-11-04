//! The identity-across-time laws of `models/intent/match.qnt` as PROPERTY tests over
//! generated real construct names (ADR-0015 decisions 8-13). The model's `edits.qnt`
//! sweep pins the four laws over an abstract 3-name pool with abstract `int` configs;
//! this suite is the red Rust twin ADR-0015 names ("the Rust pairing/property twin runs
//! the same relation on real strings"): it draws valid [`ConstructName`]s and real
//! [`ConfigFacet`]s and asserts `convergeIdempotent`, `frameLaw`, `renameSelfNeutralizes`,
//! and the `swapCorrect` class over them.
//!
//! The composite-key rungs (design D3; matcher-unification) ride the same suite: the peer
//! rung, the (family, container)-scoped injective label passes, and the collision verdicts,
//! each re-derived from the generated board rather than read off the plan's shape.
//!
//! Names are generated valid by construction (ADR-0015 decision 13): a lowercase letter
//! then 0..=14 of `[a-z0-9-]`, so lengths 1..=15 and — crucially — with this charset a
//! `.` is impossible, so the reserved `family.N` handle pattern is unmatchable and every
//! generated name is a legal interface name with no rejection path to model.

use std::collections::BTreeSet;

use dpaa2_api::core::family::Family;
use dpaa2_api::core::model::DpmacId;
use dpaa2_api::core::types::{ConstructName, TenantName};
use dpaa2_api::intent::compiled::Container;
use dpaa2_api::plan::Class;
use dpaa2_api::plan::matcher::{
    Ambiguity, BoardObject, ConfigFacet, Handle, MatchObject, MatchPlan, MatchVerdict,
    converge as converge_match, converge_class as converge_match_class, match_board,
};
use proptest::prelude::*;

// ---- the model's cone helpers, reimplemented locally (matcher.rs test-local twins) ----

/// The board objects OUTSIDE the touched cone (`observed.qnt` `outsideCone`): those whose
/// label is not a name the edit touches. This is the LABEL-SINGLETON cone — a `None`
/// label (the model's `""`) is never in any cone, so a drifted object always stays
/// outside — NOT any derived-object closure (mirrors `matcher.rs`'s `outside_cone`).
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

/// The frame law (`match.qnt` `frameLaw`, decision 12): the objects outside the touched
/// cone are byte-identical across a converge.
fn frame_law(
    pre: &BTreeSet<BoardObject>,
    post: &BTreeSet<BoardObject>,
    touched: &BTreeSet<ConstructName>,
) -> bool {
    outside_cone(pre, touched) == outside_cone(post, touched)
}

// ---- construct helpers ----

fn cname(s: &str) -> ConstructName {
    ConstructName::from(s)
}

/// A link facet with far-end tenant `cfgN` — the real projection of the model's abstract
/// unanchored config int (matcher.rs test idiom: two distinct ends stand in for 0/1).
fn link(far: &str) -> ConfigFacet {
    ConfigFacet::Link {
        ends: (TenantName::from("kernel"), TenantName::from(far)),
    }
}

fn unanchored(name: &str, far: &str, from: Option<&str>) -> MatchObject {
    MatchObject {
        family: Family::Dpni,
        name: cname(name),
        row: 0,
        container: Container::Root,
        anchor: BTreeSet::new(),
        peer: None,
        config: link(far),
        from: from.map(cname),
    }
}

/// The board a synced converge leaves from an empty board. A base converge cannot refuse
/// here (no drift ⇒ no ambiguity; `edits.qnt` lines 35-41 record ambiguity as
/// directed-only), so this is `converge_match`; the cheap never-fired guard that a refused
/// converge changes nothing lives at each call site.
fn synced(base: &BTreeSet<MatchObject>) -> BTreeSet<BoardObject> {
    converge_match(base, &BTreeSet::new())
}

/// Fresh-name generator: a valid interface name by construction (decision 13).
fn a_name() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9-]{0,14}"
}

prop_compose! {
    /// A scene: 1..=3 unanchored links (distinct generated names, far end drawn from the
    /// tiny pool {cfg0, cfg1} so equal and unequal configs both occur, no `from`) plus
    /// 0..=2 anchored ports (distinct dpmac anchors, [`ConfigFacet::Anchored`]).
    fn scene()(
        names in prop::collection::hash_set(a_name(), 1..=5),
        n_un in 1usize..=3,
        cfgs in prop::collection::vec(any::<bool>(), 3),
    ) -> BTreeSet<MatchObject> {
        let mut names: Vec<String> = names.into_iter().collect();
        names.sort();
        let n_un = n_un.min(names.len());
        let mut out = BTreeSet::new();
        for (i, nm) in names.iter().take(n_un).enumerate() {
            let far = if cfgs[i % cfgs.len()] { "cfg1" } else { "cfg0" };
            out.insert(unanchored(nm, far, None));
        }
        for (j, nm) in names.iter().skip(n_un).take(2).enumerate() {
            out.insert(MatchObject {
                family: Family::Dpni,
                name: cname(nm),
                row: 0,
                container: Container::Root,
                anchor: BTreeSet::from([DpmacId::new(7 + u32::try_from(j).unwrap())]),
                peer: None,
                config: ConfigFacet::Anchored,
                from: None,
            });
        }
        out
    }
}

/// The cheap, never-fired guard: were the base converge to refuse it would leave the
/// empty board untouched (`match.qnt` `converge`'s refused arm). Unreachable here.
fn assert_base_not_refused(base: &BTreeSet<MatchObject>, pre: &BTreeSet<BoardObject>) -> bool {
    !matches!(
        match_board(&BTreeSet::new(), base),
        MatchVerdict::Refused(_)
    ) || pre.is_empty()
}

fn names_of(base: &BTreeSet<MatchObject>) -> BTreeSet<ConstructName> {
    base.iter().map(|c| c.name.clone()).collect()
}

fn unanchored_names(base: &BTreeSet<MatchObject>) -> Vec<ConstructName> {
    base.iter()
        .filter(|c| c.anchor.is_empty())
        .map(|c| c.name.clone())
        .collect()
}

/// The far-end pool member of an unanchored object, for a config flip.
fn far_of(c: &MatchObject) -> Option<&TenantName> {
    match &c.config {
        ConfigFacet::Link { ends } => Some(&ends.1),
        _ => None,
    }
}

proptest! {
    /// convergeIdempotent (`match.qnt`, decisions 9-11): a second converge is a no-op.
    #[test]
    fn converge_is_idempotent(base in scene()) {
        let pre = synced(&base);
        prop_assert!(assert_base_not_refused(&base, &pre));
        prop_assert_eq!(converge_match(&base, &pre), pre);
    }

    /// frameLaw (`match.qnt`, decision 12) over each single edit of the alphabet: an edit
    /// touching only its cone perturbs no object outside it (byte-identical outside).
    #[test]
    fn frame_law_over_single_edits(
        base in scene(),
        fresh in a_name(),
        which in 0u8..5,
        sel in any::<prop::sample::Index>(),
    ) {
        let pre = synced(&base);
        prop_assert!(assert_base_not_refused(&base, &pre));
        let existing = names_of(&base);
        let fresh = cname(&fresh);

        let (post, touched) = match which {
            // Add a fresh unanchored construct — cone {name}.
            0 => {
                prop_assume!(!existing.contains(&fresh));
                let mut edited = base.clone();
                edited.insert(unanchored(fresh.as_str(), "cfg0", None));
                let touched = BTreeSet::from([fresh.clone()]);
                (converge_match(&edited, &pre), touched)
            }
            // Remove one construct — cone {name}.
            1 => {
                let victim = (*sel.get(&base.iter().collect::<Vec<_>>())).clone();
                let mut edited = base.clone();
                edited.remove(&victim);
                let touched = BTreeSet::from([victim.name.clone()]);
                (converge_match(&edited, &pre), touched)
            }
            // Flip one unanchored construct's config — cone {name}.
            2 => {
                let uns: Vec<&MatchObject> =
                    base.iter().filter(|c| c.anchor.is_empty()).collect();
                let victim = sel.get(&uns);
                let far = if far_of(victim).is_some_and(|f| f.as_str() == "cfg0") {
                    "cfg1"
                } else {
                    "cfg0"
                };
                let mut edited = base.clone();
                edited.remove(*victim);
                edited.insert(unanchored(victim.name.as_str(), far, None));
                let touched = BTreeSet::from([victim.name.clone()]);
                (converge_match(&edited, &pre), touched)
            }
            // Rename one construct to a fresh name, stamping `from` — cone {old, new}.
            3 => {
                prop_assume!(!existing.contains(&fresh));
                let victim = (*sel.get(&base.iter().collect::<Vec<_>>())).clone();
                let mut renamed = victim.clone();
                renamed.name = fresh.clone();
                renamed.from = Some(victim.name.clone());
                let mut edited = base.clone();
                edited.remove(&victim);
                edited.insert(renamed);
                let touched = BTreeSet::from([victim.name.clone(), fresh.clone()]);
                (converge_match(&edited, &pre), touched)
            }
            // Wipe one board label to None (a firmware reset) — cone {the wiped label}.
            _ => {
                let objs: Vec<&BoardObject> = pre.iter().collect();
                let victim = sel.get(&objs);
                let Some(label) = victim.label.clone() else {
                    // Every synced object carries a label, so this is unreachable.
                    return Ok(());
                };
                let drifted: BTreeSet<BoardObject> = pre
                    .iter()
                    .map(|o| {
                        if o.handle == victim.handle {
                            BoardObject { label: None, ..o.clone() }
                        } else {
                            o.clone()
                        }
                    })
                    .collect();
                let touched = BTreeSet::from([label]);
                // Intent unchanged; the drift is repaired by the converge (decision 9).
                (converge_match(&base, &drifted), touched)
            }
        };
        prop_assert!(
            frame_law(&pre, &post, &touched),
            "an edit touching {touched:?} perturbed an object outside its cone"
        );
    }

    /// renameSelfNeutralizes (`match.qnt`, decision 10) on real names: after one converge
    /// under a rename, the SAME intent re-matches with an empty `renamed` set.
    #[test]
    fn rename_self_neutralizes_on_real_names(
        base in scene(),
        fresh in a_name(),
        sel in any::<prop::sample::Index>(),
    ) {
        let pre = synced(&base);
        prop_assert!(assert_base_not_refused(&base, &pre));
        let fresh = cname(&fresh);
        prop_assume!(!names_of(&base).contains(&fresh));

        let uns = unanchored_names(&base);
        let old = sel.get(&uns).clone();
        let victim = base.iter().find(|c| c.name == old).unwrap().clone();
        let mut renamed = victim.clone();
        renamed.name = fresh.clone();
        renamed.from = Some(old);
        let mut edited = base.clone();
        edited.remove(&victim);
        edited.insert(renamed);

        let converged = converge_match(&edited, &pre);
        match match_board(&converged, &edited) {
            MatchVerdict::Ok(plan) => {
                prop_assert!(plan.renamed.is_empty(), "the widening did not self-neutralize");
            }
            MatchVerdict::Refused(rs) => prop_assert!(false, "re-match refused: {rs:?}"),
        }
    }

    /// swapCorrect (`match.qnt`, decision 10) generalized: two unanchored constructs with
    /// DIFFERENT configs, names swapped (each `from` = the other), yield exactly two pairs
    /// through the rename rung, cross-bound, configs travelling with their objects, headline
    /// Hitless, and idempotent after.
    #[test]
    fn swap_is_hitless_and_correct(
        names in prop::collection::hash_set(a_name(), 2..=2),
    ) {
        let names: Vec<String> = names.into_iter().collect();
        let (n1, n2) = (names[0].as_str(), names[1].as_str());
        let base = BTreeSet::from([
            unanchored(n1, "cfg0", None),
            unanchored(n2, "cfg1", None),
        ]);
        let pre = synced(&base);
        // Each object keeps its config; the names swap, each `from` the other's name.
        let swapped = BTreeSet::from([
            unanchored(n1, "cfg1", Some(n2)),
            unanchored(n2, "cfg0", Some(n1)),
        ]);

        let plan = match match_board(&pre, &swapped) {
            MatchVerdict::Ok(p) => p,
            MatchVerdict::Refused(rs) => return Err(TestCaseError::fail(format!("swap refused: {rs:?}"))),
        };
        prop_assert_eq!(plan.pairs.len(), 2);
        prop_assert_eq!(&plan.renamed, &plan.pairs, "both bound through the rename rung");
        prop_assert!(plan.created.is_empty() && plan.removed.is_empty());
        prop_assert_eq!(converge_match_class(&swapped, &pre), Class::Hitless);

        let handle_of = |board: &BTreeSet<BoardObject>, lbl: &str| {
            board.iter().find(|o| o.label.as_ref() == Some(&cname(lbl))).unwrap().handle
        };
        let (h1, h2) = (handle_of(&pre, n1), handle_of(&pre, n2));

        let post = converge_match(&swapped, &pre);
        let p1 = post.iter().find(|o| o.label.as_ref() == Some(&cname(n1))).unwrap();
        let p2 = post.iter().find(|o| o.label.as_ref() == Some(&cname(n2))).unwrap();
        // Cross-bound: n1 now rides old n2's handle and vice versa.
        prop_assert_eq!(p1.handle, h2, "new {} <- old {}'s object", n1, n2);
        prop_assert_eq!(p2.handle, h1, "new {} <- old {}'s object", n2, n1);
        // Configs travel WITH their objects (no attribute repair).
        prop_assert_eq!(&p1.config, &link("cfg1"));
        prop_assert_eq!(&p2.config, &link("cfg0"));
        // A fixpoint after the swap.
        prop_assert_eq!(converge_match(&swapped, &post), post);
    }
}

// ---- the composite-key rungs (design D3; matcher-unification) ----

/// The tenant container the sibling scenes place rows in.
fn tenant_container(k: &str) -> Container {
    Container::Child(TenantName::from(k))
}

/// Row `row` of construct `construct` in container `k`, wired to `peer`, far end `far`.
fn sibling(
    construct: &ConstructName,
    row: u32,
    k: &Container,
    peer: Option<&ConstructName>,
    far: &str,
) -> MatchObject {
    MatchObject {
        family: Family::Dpni,
        name: construct.clone(),
        row,
        container: k.clone(),
        anchor: BTreeSet::new(),
        peer: peer.cloned(),
        config: link(far),
        from: None,
    }
}

/// A board row labelled `tag` in container `k`, observed wired to `peer`, far end `far`.
fn board_row(
    handle: u32,
    tag: Option<&ConstructName>,
    k: &Container,
    peer: Option<&ConstructName>,
    far: &str,
) -> BoardObject {
    BoardObject {
        family: Family::Dpni,
        handle: Handle::new(handle),
        label: tag.cloned(),
        container: k.clone(),
        anchor: BTreeSet::new(),
        peer: peer.cloned(),
        config: link(far),
    }
}

fn plan_or_fail(
    board: &BTreeSet<BoardObject>,
    compiled: &BTreeSet<MatchObject>,
) -> Result<MatchPlan, TestCaseError> {
    match match_board(board, compiled) {
        MatchVerdict::Ok(plan) => Ok(plan),
        MatchVerdict::Refused(rs) => Err(TestCaseError::fail(format!("refused: {rs:?}"))),
    }
}

/// Injectivity re-derived from the plan's pairs (`match.qnt` `matchInjective`): no board
/// row bound twice, no compiled row bound twice.
fn injective(plan: &MatchPlan) -> bool {
    let handles: BTreeSet<Handle> = plan.pairs.iter().map(|p| p.handle).collect();
    let rows: BTreeSet<&MatchObject> = plan.pairs.iter().map(|p| &p.compiled).collect();
    handles.len() == plan.pairs.len() && rows.len() == plan.pairs.len()
}

proptest! {
    /// peerSelectsTest generalized (`match.qnt` `peerRung`): 2..=3 rows of one construct
    /// in one container, each wired to its own member, observed under shuffled handles
    /// beside an unwired lower-handle row of the same label and config. Every claimant
    /// binds the row observed on ITS wire — the peer rung beats the min-handle tie-break —
    /// and the unwired row is the one removed.
    #[test]
    fn peer_rung_binds_the_wired_row(
        construct in a_name(),
        peers in prop::collection::btree_set(a_name(), 2..=3),
        order in Just(vec![1u32, 2, 3]).prop_shuffle(),
    ) {
        let construct = cname(&construct);
        let k = tenant_container("t");
        let peers: Vec<ConstructName> = peers.iter().map(|p| cname(p)).collect();
        let compiled: BTreeSet<MatchObject> = peers
            .iter()
            .zip(0u32..)
            .map(|(p, r)| sibling(&construct, r, &k, Some(p), "cfg0"))
            .collect();
        let mut board: BTreeSet<BoardObject> = peers
            .iter()
            .zip(&order)
            .map(|(p, h)| board_row(*h, Some(&construct), &k, Some(p), "cfg0"))
            .collect();
        board.insert(board_row(0, Some(&construct), &k, None, "cfg0"));

        let plan = plan_or_fail(&board, &compiled)?;
        prop_assert_eq!(plan.pairs.len(), peers.len());
        for p in &plan.pairs {
            let o = board.iter().find(|o| o.handle == p.handle).unwrap();
            prop_assert_eq!(&o.peer, &p.compiled.peer, "a claimant bound off its wire");
        }
        prop_assert_eq!(plan.removed, BTreeSet::from([Handle::new(0)]));
    }

    /// Injective traversal over sibling scenes (`match.qnt` `matchInjective`, the
    /// traversal arm): a construct owns 2..=3 rows, each wired to its own member or
    /// unwired, spread over two containers beside a lone construct. After a converge and
    /// one perturbation — labels wiped on some of its rows, or a config edit on every row — the
    /// re-match binds injectively, never across containers, and stays a fixpoint that
    /// consumes no rename.
    #[test]
    fn sibling_scenes_bind_injectively_within_containers(
        names in prop::collection::btree_set(a_name(), 2..=2),
        n in 2usize..=3,
        wired in prop::collection::vec(any::<bool>(), 3),
        placed in prop::collection::vec(any::<bool>(), 3),
        wiped in prop::collection::vec(any::<bool>(), 4),
        edit_config in any::<bool>(),
    ) {
        let names: Vec<ConstructName> = names.iter().map(|s| cname(s)).collect();
        let (fab, lone) = (&names[0], &names[1]);
        let (ka, kb) = (tenant_container("a"), tenant_container("b"));
        let members = [cname("m0"), cname("m1"), cname("m2")];
        let build = |far: &str| -> BTreeSet<MatchObject> {
            let mut out: BTreeSet<MatchObject> = (0..n)
                .map(|i| {
                    let k = if placed[i] { &ka } else { &kb };
                    let r = u32::try_from(i).unwrap();
                    sibling(fab, r, k, wired[i].then_some(&members[i]), far)
                })
                .collect();
            out.insert(sibling(lone, 0, &ka, None, "cfg1"));
            out
        };
        let base = build("cfg0");
        let pre = synced(&base);
        prop_assert!(assert_base_not_refused(&base, &pre));

        let (intent, board) = if edit_config {
            (build("cfg1"), pre.clone())
        } else {
            let drifted: BTreeSet<BoardObject> = pre
                .iter()
                .zip(&wiped)
                .map(|(o, w)| {
                    // Drift reaches one construct's rows (`edits.qnt` `driftLabel`): two
                    // constructs drifted with differing configs is the directed-only refusal.
                    if *w && o.label.as_ref() == Some(fab) {
                        BoardObject { label: None, ..o.clone() }
                    } else {
                        o.clone()
                    }
                })
                .collect();
            (base.clone(), drifted)
        };

        let plan = plan_or_fail(&board, &intent)?;
        prop_assert!(injective(&plan), "a row bound twice");
        for p in &plan.pairs {
            let o = board.iter().find(|o| o.handle == p.handle).unwrap();
            prop_assert_eq!(&o.container, &p.compiled.container, "a bind crossed containers");
        }
        let once = converge_match(&intent, &board);
        prop_assert_eq!(converge_match(&intent, &once), once.clone());
        let again = plan_or_fail(&once, &intent)?;
        prop_assert!(injective(&again));
        prop_assert!(again.renamed.is_empty(), "the converged board consumed a rename");
    }

    /// The collision verdicts (`match.qnt` `labelConfigRung`, `labelRefusals`,
    /// `labelFungibleRung`), re-derived from the board: one claimant over 2..=3 unwired
    /// rows of its label in one container. A row of the claimant's config binds; else rows
    /// whose configs differ refuse by (family, container, label) and the converge changes
    /// nothing; else the interchangeable rows bind one by min handle.
    #[test]
    fn collision_verdict_follows_board_configs(
        construct in a_name(),
        fars in prop::collection::vec(0u8..2, 2..=3),
        claim in 0u8..3,
    ) {
        let construct = cname(&construct);
        let k = tenant_container("t");
        let far = |v: u8| format!("cfg{v}");
        let board: BTreeSet<BoardObject> = fars
            .iter()
            .zip(1u32..)
            .map(|(v, h)| board_row(h, Some(&construct), &k, None, &far(*v)))
            .collect();
        let compiled = BTreeSet::from([sibling(&construct, 0, &k, None, &far(claim))]);
        let configs: BTreeSet<u8> = fars.iter().copied().collect();

        match match_board(&board, &compiled) {
            MatchVerdict::Ok(plan) => {
                prop_assert_eq!(plan.pairs.len(), 1);
                let bound = plan.pairs.first().unwrap().handle;
                let o = board.iter().find(|o| o.handle == bound).unwrap();
                if configs.contains(&claim) {
                    prop_assert_eq!(&o.config, &link(&far(claim)), "config read-back did not narrow");
                } else {
                    prop_assert_eq!(configs.len(), 1, "differing rows bound without refusing");
                    prop_assert_eq!(bound, Handle::new(1), "the fungible bind is not min handle");
                }
            }
            MatchVerdict::Refused(rs) => {
                prop_assert!(!configs.contains(&claim) && configs.len() > 1, "a sound bind refused");
                prop_assert_eq!(rs, BTreeSet::from([Ambiguity {
                    family: Family::Dpni,
                    container: k.clone(),
                    label: Some(construct.clone()),
                }]));
                prop_assert_eq!(converge_match(&compiled, &board), board);
            }
        }
    }

    /// The duplicate arm (`match.qnt` `duplicateRefusals`; design D4; matcher-unification),
    /// re-derived from the board: one claimant of a dprc, dpsw, or dpdmux construct over
    /// 1..=3 rows of its label in one container, configs drawn freely. Two or more rows
    /// refuse by (family, container, label) whatever their configs and the converge
    /// changes nothing; a lone row binds.
    #[test]
    fn singleton_duplicates_refuse_whatever_config(
        construct in a_name(),
        family in prop::sample::select(vec![Family::Dprc, Family::Dpsw, Family::Dpdmux]),
        fars in prop::collection::vec(0u8..2, 1..=3),
        claim in 0u8..2,
    ) {
        let construct = cname(&construct);
        let k = tenant_container("t");
        let far = |v: u8| format!("cfg{v}");
        let board: BTreeSet<BoardObject> = fars
            .iter()
            .zip(1u32..)
            .map(|(v, h)| BoardObject { family, ..board_row(h, Some(&construct), &k, None, &far(*v)) })
            .collect();
        let compiled = BTreeSet::from([MatchObject {
            family,
            ..sibling(&construct, 0, &k, None, &far(claim))
        }]);

        match (match_board(&board, &compiled), board.len()) {
            (MatchVerdict::Ok(plan), 1) => prop_assert_eq!(plan.pairs.len(), 1),
            (MatchVerdict::Refused(rs), n) if n > 1 => {
                prop_assert_eq!(rs, BTreeSet::from([Ambiguity {
                    family,
                    container: k.clone(),
                    label: Some(construct.clone()),
                }]));
                prop_assert_eq!(converge_match(&compiled, &board), board);
            }
            (verdict, n) => prop_assert!(false, "{} rows gave {:?}", n, verdict),
        }
    }
}
