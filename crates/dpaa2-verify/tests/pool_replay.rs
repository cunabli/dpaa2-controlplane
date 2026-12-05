//! The pool-lifecycle ITF-replay CI rung (pool-objects task 4.1): every committed pool trace
//! replays green through the task-2.1/2.2 P3 count surface, board-free. The model is the
//! oracle — a regenerated trace whose counts the Rust pure functions no longer reproduce
//! fails here loudly; regenerate with `pnpm model:freeze-pool` and reconcile the
//! transcription.
//!
//! Each trace is a directed run of `models/families/dpbp_lifecycle.qnt` `dpbp_lifecycle` (the
//! representative trio twin; dpmcp/dpcon are byte-identical `CEILING = 3` instantiations).
//! The ITF carries the two state vars (`s`/`conv`) but not the action between them, so the
//! replayer reduces each state to its [`PoolCensus`] count vocabulary and infers the
//! transition from the count delta (mirroring `pool_lifecycle`'s action set). The
//! conformance is threefold: at every state the count↔individual boundary isomorphism
//! (`managed() == managedCount` exactly, the drawn-foreign facet netted out; bead
//! dpaa2-controlplane-960.21, pool-objects design D2) and the
//! shrink-below-draw duality hold; at every create/grow/shrink/prune transition the enabling
//! predicate ([`PoolCensus::admits_create`]/`grow_enabled`/`shrink_enabled`) that let the
//! model action fire is asserted true; and the two `.fail()` refusals and the
//! `ShrinkBelowDraw` flag are witnessed against the oracle by dedicated tests below.
//!
//! A frozen pool population over the ceiling has no MC-legal state, so the reader has no
//! census for it and the replay fails at decode — a model↔core divergence made loud
//! (DPBP-I7; ADR-0011).

use std::collections::BTreeSet;

use dpaa2_api::core::inventory::Ceiling;
use dpaa2_api::families::pool_lifecycle::{
    CustodyScope, PoolCensus, PoolFamily, ShrinkBelowDraw, drift_disposition,
};
use dpaa2_verify::intent::pool_itf::{
    BORN_ORDINAL, CEILING, POOL_CONTAINER, POOL_FAMILY, PoolStep, PoolWorld, parse_pool_trace,
};
use dpaa2_verify::itf::model_def;

/// The dpbp representative family. The model's `dpbp.qnt` `CEILING = 3` is a STATIC capacity
/// bracket the population grows into (the model carries no external drain, so `poolPopulation <
/// CEILING` is its admit law and `population <= CEILING` its invariant), so the twin honors it
/// as [`Ceiling::Observed`], not the board's live-free [`Ceiling::Counted`] — bead
/// dpaa2-controlplane-b4c split the two semantics, and under that split only `Observed`
/// reproduces the model's `population < CEILING` verdict the frozen traces were cut under (no
/// trace is re-frozen; the live-free Counted semantic is exercised by the `pool_lifecycle` unit
/// tests and the V-CEIL-1 board suite, which the model does not represent).
const FAMILY: PoolFamily = POOL_FAMILY;

/// The model's static capacity bracket as a [`Ceiling`] (DPBP-I7). `Observed` carries a
/// `String` provenance so it cannot be a `const`.
fn ceiling() -> Ceiling {
    Ceiling::Observed {
        n: CEILING,
        provenance: "dpbp.qnt CEILING (model static bracket)".to_owned(),
    }
}

/// The DPL-born boot object present in every state (`pool_lifecycle` `born`).
const BORN: (dpaa2_api::core::family::Family, u32) = (POOL_FAMILY.family(), BORN_ORDINAL);

/// Every committed trace under `models/traces/families/dpbp/`, with the model face it pins.
/// The stems carry the `dpbp_lifecycle::pool_lifecycle::` prefix quint gives an inherited run.
const TRACES: &[(&str, &str)] = &[
    (
        "dpbp_lifecycle::pool_lifecycle::custodyCycleTest",
        "custody cycle: create → free-pool → draw → return",
    ),
    (
        "dpbp_lifecycle::pool_lifecycle::dirtyReturnTest",
        "DPBP-I3: a return restores membership without a reset",
    ),
    (
        "dpbp_lifecycle::pool_lifecycle::censusRefusesAtCeilingTest",
        "DPBP-I7: create-until-refused; at the ceiling the create is disabled",
    ),
    (
        "dpbp_lifecycle::pool_lifecycle::convergenceGrowTest",
        "deficit → grow to the derived count",
    ),
    (
        "dpbp_lifecycle::pool_lifecycle::freeOnlyShrinkTest",
        "surplus → free-only shrink; the drawn survives",
    ),
    (
        "dpbp_lifecycle::pool_lifecycle::drawnNeverShrunkTest",
        "a drawn individual is never a shrink victim",
    ),
    (
        "dpbp_lifecycle::pool_lifecycle::shrinkBelowDrawRefusedTest",
        "ShrinkBelowDraw: requirement below draw surfaces a refusal, not a teardown",
    ),
    (
        "dpbp_lifecycle::pool_lifecycle::prunePreservesDplBornTest",
        "prune removes an undeclared free object; the DPL-born survives",
    ),
    (
        "dpbp_lifecycle::pool_lifecycle::idempotentReconvergeTest",
        "a converged state enables no grow, shrink, or prune",
    ),
    (
        "dpbp_lifecycle::pool_lifecycle::managedSurplusReclaimsTest",
        "managed surplus reclaims via the unplug probe: plugged-free unplugs then destroys",
    ),
    (
        "dpbp_lifecycle::pool_lifecycle::teardownWalkTest",
        "teardown orders consumers before pools; the freed managed then unplugs and destroys",
    ),
    (
        "dpbp_lifecycle::pool_lifecycle::envBornDrawnNetsTest",
        "environment draws the DPL-born; it nets out of the draw guard (V-POOL-6)",
    ),
    (
        "dpbp_lifecycle::pool_lifecycle::envForeignDrawnFoldsTest",
        "a drawn foreign is its own facet netted out of managed (the isomorphism witness, design D2)",
    ),
    (
        "dpbp_lifecycle::pool_lifecycle::envForeignDrawnGrowsTest",
        "grow fires atop a drawn foreign — the count surface sees the true deficit",
    ),
    (
        "dpbp_lifecycle::pool_lifecycle::envCohabitantPrunedTest",
        "convergence under interference: the adversary's free cohabitant is reclaimed",
    ),
    (
        "dpbp_lifecycle::pool_lifecycle::rootSurplusResidueTest",
        "root grow-only: a managed surplus is residue; prune reaches only the never-plugged foreign (ADR-0020)",
    ),
];

fn load(file: &str) -> String {
    let path = format!(
        "{}/../../models/traces/families/dpbp/{file}.itf.json",
        env!("CARGO_MANIFEST_DIR")
    );
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {path}: {e}"))
}

/// A trace/core disagreement — a FINDING, surfaced loudly, never papered over.
fn finding(file: &str, step: usize, msg: &str) -> ! {
    panic!("{file}: trace/core disagreement at step {step}: {msg}");
}

/// The per-state conformance: the count↔individual isomorphism, the shrink-below-draw
/// duality, and the drift/refusal agreement (pool-objects design D2/D3).
fn check_state(file: &str, i: usize, w: &PoolWorld) {
    assert!(
        w.drawn.is_disjoint(&w.unplugged),
        "{file} step {i}: POOL_CUSTODY (DPBP-I2, rule 12) — a drawn object left the plugged pool (drawn disjoint unplugged)"
    );
    assert!(
        w.present.contains(&BORN),
        "{file} step {i}: POOL_DPL_SURVIVES (pool-objects design D3, rule 12) — the DPL-born object is absent"
    );
    // managed() nets the drawn-foreign facet out, so it equals managedCount exactly — the count↔individual boundary law (bead dpaa2-controlplane-960.21).
    if w.census.managed() != w.managed_count {
        finding(
            file,
            i,
            &format!(
                "census.managed() {} != managedCount {} (drawn-foreign facet {} netted out)",
                w.census.managed(),
                w.managed_count,
                w.foreign_drawn
            ),
        );
    }
    assert_eq!(
        w.census.shrinks_below_draw(w.derived_req),
        w.derived_req < w.census.drawn_managed(),
        "{file} step {i}: shrink-below-draw is `requirement < drawn_managed` (the DPL-born nets out, V-POOL-6)"
    );
    match drift_disposition(FAMILY, w.census, w.derived_req, &ceiling(), w.scope) {
        Ok(d) => {
            assert!(
                !w.refusal,
                "{file} step {i}: the refusal flag is set but drift accepts"
            );
            // Child prune reaches every foreign-free member; root only the never-plugged (ADR-0020 decision 4).
            let expected_prune = match w.scope {
                CustodyScope::ChildScope => w.census.foreign_free(),
                CustodyScope::RootScope => w.census.foreign_free_unplugged(),
            };
            assert_eq!(d.prune, expected_prune, "{file} step {i}: prune");
            assert!(
                d.destroy <= w.census.managed_free(),
                "{file} step {i}: destroy stays within the free managed set (drawn never a victim)"
            );
            assert!(
                d.create >= 0 && d.destroy >= 0 && d.prune >= 0,
                "{file} step {i}: non-negative deltas"
            );
        }
        Err(sbd) => {
            assert_eq!(
                sbd.requirement, w.derived_req,
                "{file} step {i}: refusal req"
            );
            assert_eq!(
                sbd.drawn,
                w.census.drawn_managed(),
                "{file} step {i}: refusal drawn count (the netted guard base)"
            );
        }
    }
}

/// The per-transition conformance: the enabling predicate that let the model action fire is
/// driven and asserted true (`pool_lifecycle` `createPooledAt`/`growCreateAt`/
/// `shrinkDestroyAt`/`pruneAt` guards). draw/return/plug/retarget carry no population delta
/// and are covered by [`check_state`] alone.
fn check_transition(file: &str, i: usize, prev: &PoolWorld, w: &PoolWorld) {
    // The unplug probe (pool-objects design D10): an already-present object leaving the plugged
    // pool must be a managed, undrawn individual (the `shrinkUnplugAt` guard); a just-created one is excluded.
    for o in w.unplugged.difference(&prev.unplugged) {
        if !prev.present.contains(o) {
            continue;
        }
        if !prev.managed.contains(o) {
            finding(file, i, "an unplug probe cleared a non-managed individual");
        }
        if prev.drawn.contains(o) {
            finding(
                file,
                i,
                "an unplug probe cleared a drawn individual (the probe must refuse a live draw)",
            );
        }
    }

    let dpop = w.census.population() - prev.census.population();
    if dpop > 0 {
        // A create fired: the census ceiling gate admitted it (DPBP-I7).
        if !prev.census.admits_create(&ceiling()) {
            finding(file, i, "a create fired past the disabled census gate");
        }
        if w.managed_count > prev.managed_count
            && !prev.census.grow_enabled(prev.derived_req, &ceiling())
        {
            finding(file, i, "a managed grow fired without an enabled deficit");
        }
    } else if dpop < 0 {
        if w.managed_count < prev.managed_count {
            // A managed shrink: surplus with a free managed victim.
            if !prev.census.shrink_enabled(prev.derived_req) {
                finding(file, i, "a shrink fired without an enabled surplus");
            }
            // `shrinkDestroyAt` destroys only a probe-cleared (unplugged) individual — the two-step reclaim; a still-plugged managed victim means the probe was skipped (pool-objects design D10).
            for o in prev.present.difference(&w.present) {
                if prev.managed.contains(o) && !prev.unplugged.contains(o) {
                    finding(
                        file,
                        i,
                        "a managed shrink destroyed a still-plugged individual (unplug probe skipped)",
                    );
                }
            }
        } else {
            let d = drift_disposition(
                FAMILY,
                prev.census,
                prev.derived_req,
                &ceiling(),
                prev.scope,
            )
            .unwrap_or_else(|_| finding(file, i, "a prune fired at a refusing census"));
            let prunable = match prev.scope {
                CustodyScope::ChildScope => prev.census.foreign_free(),
                CustodyScope::RootScope => prev.census.foreign_free_unplugged(),
            };
            if !(prunable > 0 && d.prune > 0) {
                finding(file, i, "a prune fired with no foreign-free object");
            }
        }
    }
}

/// The last decoded world of a run (the state before a `.fail()` sentinel, or the final
/// state).
fn last_world(steps: &[PoolStep]) -> &PoolWorld {
    steps
        .iter()
        .rev()
        .find_map(|s| match s {
            PoolStep::World(w) => Some(w),
            PoolStep::Refused => None,
        })
        .expect("a run has at least one world")
}

#[test]
fn pool_traces_replay_green() {
    for (file, face) in TRACES {
        let steps = parse_pool_trace(&load(file)).unwrap_or_else(|e| panic!("{file}: {e}"));
        assert!(
            matches!(steps.first(), Some(PoolStep::World(_))),
            "{file} ({face}): a directed run starts at a world"
        );
        let mut prev: Option<&PoolWorld> = None;
        for (i, step) in steps.iter().enumerate() {
            match step {
                // A `.fail()` step is a disabled guard, always the run's terminal state.
                PoolStep::Refused => assert_eq!(
                    i,
                    steps.len() - 1,
                    "{file} ({face}): a refused (.fail) step must be terminal"
                ),
                PoolStep::World(w) => {
                    check_state(file, i, w);
                    if let Some(p) = prev {
                        check_transition(file, i, p, w);
                    }
                    prev = Some(w);
                }
            }
        }
    }
}

/// DPBP-I7 (ADR-0011): at the ceiling a create is refused as a disabled guard. The frozen
/// `.fail()` tail leaves the ceiling-full world as the last decoded state; the census gate
/// and the grow guard are both off over it.
#[test]
fn census_refuses_at_the_ceiling() {
    let steps = parse_pool_trace(&load(
        "dpbp_lifecycle::pool_lifecycle::censusRefusesAtCeilingTest",
    ))
    .unwrap();
    let w = last_world(&steps);
    assert!(
        !w.census.admits_create(&ceiling()),
        "the population is at the ceiling, so a create is disabled"
    );
    assert!(
        !w.census.grow_enabled(w.derived_req, &ceiling()),
        "no grow fires past the census gate"
    );
}

/// A requirement below the drawn count surfaces the typed [`ShrinkBelowDraw`] refusal — never
/// a teardown of a live consumer (pool-objects design D3). The refusal-flagged world drives
/// the oracle refusal, matching by requirement and drawn count.
#[test]
fn shrink_below_draw_refuses_by_name_and_count() {
    let steps = parse_pool_trace(&load(
        "dpbp_lifecycle::pool_lifecycle::shrinkBelowDrawRefusedTest",
    ))
    .unwrap();
    let w = steps
        .iter()
        .find_map(|s| match s {
            PoolStep::World(w) if w.refusal => Some(w),
            _ => None,
        })
        .expect("the run reaches the refusal flag");
    let err = drift_disposition(FAMILY, w.census, w.derived_req, &ceiling(), w.scope)
        .expect_err("a requirement below draw refuses");
    assert_eq!(
        err,
        ShrinkBelowDraw {
            family: FAMILY,
            requirement: w.derived_req,
            // drawn_managed is the netted base the guard consumes (`shrinks_below_draw`; pool-objects design D9, rule 12).
            drawn: w.census.drawn_managed(),
        }
    );
}

/// A drawn individual is never a shrink victim (pool-objects design D3): even at a surplus the
/// oracle's destroy count stays within the free managed set, so the drawn object the model
/// refused to tear down (`shrinkDestroyAt(first).fail()`) survives.
#[test]
fn drawn_individual_is_never_a_shrink_victim() {
    let steps = parse_pool_trace(&load(
        "dpbp_lifecycle::pool_lifecycle::drawnNeverShrunkTest",
    ))
    .unwrap();
    let w = last_world(&steps);
    assert!(w.census.drawn() > 0, "the run holds a drawn individual");
    let d = drift_disposition(FAMILY, w.census, w.derived_req, &ceiling(), w.scope)
        .expect("a free shrink, not a refusal");
    assert!(d.destroy > 0, "the surplus shrinks");
    assert!(
        d.destroy <= w.census.managed_free(),
        "the shrink takes only free managed individuals, so the drawn one survives"
    );
}

/// The DPL-born nets out of the draw guard (V-POOL-6; pool-objects design D3): the environment
/// draws `born`, so the netted guard base [`PoolCensus::drawn_managed`] is 0 even with the raw
/// draw on the books — the refusal the un-netted census would raise never fires, drift accepts.
#[test]
fn born_drawn_nets_out_of_the_draw_guard() {
    let steps = parse_pool_trace(&load(
        "dpbp_lifecycle::pool_lifecycle::envBornDrawnNetsTest",
    ))
    .unwrap();
    let w = last_world(&steps);
    assert!(
        w.census.born_drawn() > 0,
        "the environment drew the DPL-born"
    );
    // drawn_managed is the netted guard base; raw drawn still carries the born draw.
    assert_eq!(
        w.census.drawn_managed(),
        0,
        "the born draw nets out of the guard base"
    );
    assert!(
        !w.census.shrinks_below_draw(w.derived_req),
        "a requirement of 0 raises no refusal once the born draw is netted"
    );
    assert!(
        drift_disposition(FAMILY, w.census, w.derived_req, &ceiling(), w.scope).is_ok(),
        "drift accepts: the un-netted census would refuse, the netted one does not"
    );
}

/// A drawn foreign splits out of managed (bead dpaa2-controlplane-960.21): the environment draws
/// the undeclared cohabitant, [`PoolCensus::foreign_drawn`] carries it as its own facet, and
/// [`PoolCensus::managed`] nets it out — so the count↔individual isomorphism `managed() ==
/// managedCount` holds with `foreign_drawn > 0` witnessing the split non-vacuously.
#[test]
fn drawn_foreign_splits_out_of_managed() {
    let steps = parse_pool_trace(&load(
        "dpbp_lifecycle::pool_lifecycle::envForeignDrawnFoldsTest",
    ))
    .unwrap();
    let w = steps
        .iter()
        .find_map(|s| match s {
            PoolStep::World(w) if w.census.foreign_drawn() > 0 => Some(w),
            _ => None,
        })
        .expect("the run reaches a drawn foreign");
    assert!(
        w.census.foreign_drawn() > 0,
        "the split is witnessed, not vacuous"
    );
    assert_eq!(
        w.census.managed(),
        w.managed_count,
        "the drawn foreign is netted out of managed, not folded in"
    );
}

/// A tampered census must break the diff — the replay is load-bearing, not a rubber stamp
/// (mirrors `dpni_replay.rs`'s divergence guard). The converged final world drifts to nothing;
/// a census carrying one extra foreign-free object drifts to a prune.
#[test]
fn replay_detects_a_diverging_world() {
    let steps =
        parse_pool_trace(&load("dpbp_lifecycle::pool_lifecycle::convergenceGrowTest")).unwrap();
    let w = last_world(&steps);
    let frozen = drift_disposition(FAMILY, w.census, w.derived_req, &ceiling(), w.scope);
    let c = w.census;
    let tampered = PoolCensus::new(
        c.population() + 1,
        c.free() + 1,
        c.drawn(),
        c.born(),
        c.foreign_free() + 1,
        c.born_drawn(),
    );
    assert_ne!(
        frozen,
        drift_disposition(FAMILY, tampered, w.derived_req, &ceiling(), w.scope),
        "an extra foreign-free object must diverge from the converged world"
    );
}

/// The committed trace set is exactly the `TRACES` table — a dropped or unlisted trace file
/// fails CI rather than silently shrinking coverage.
#[test]
fn every_committed_trace_is_listed() {
    let dir = format!(
        "{}/../../models/traces/families/dpbp",
        env!("CARGO_MANIFEST_DIR")
    );
    let on_disk: BTreeSet<String> = std::fs::read_dir(&dir)
        .unwrap_or_else(|e| panic!("read {dir}: {e}"))
        .filter_map(Result::ok)
        .filter_map(|e| e.file_name().into_string().ok())
        .filter_map(|n| n.strip_suffix(".itf.json").map(str::to_owned))
        .collect();
    for (file, _) in TRACES {
        assert!(
            on_disk.contains(*file),
            "listed trace {file} is missing on disk"
        );
    }
    assert_eq!(
        on_disk.len(),
        TRACES.len(),
        "an unlisted trace file is present"
    );
}

/// The decoder rejects a pool population over the ceiling — the DPBP-I7 envelope made loud (a
/// hand-built trace stands in for a regenerated one the core no longer reproduces).
#[test]
fn decode_rejects_a_population_over_the_ceiling() {
    let obj = |n: u32| {
        format!(
            r##"[{{"fam":{{"tag":"Dpbp","value":{{"#tup":[]}}}},"num":{{"#bigint":"{n}"}}}},{{"parent":{{"tag":"Some","value":{{"fam":{{"tag":"Dprc","value":{{"#tup":[]}}}},"num":{{"#bigint":"1"}}}}}},"plugged":true,"allocatedBy":{{"tag":"None","value":{{"#tup":[]}}}}}}]"##
        )
    };
    let objs = (0..4).map(obj).collect::<Vec<_>>().join(",");
    let json = format!(
        r##"{{"states":[{{"conv":{{"derivedReq":{{"#bigint":"0"}},"managed":{{"#set":[]}},"refusal":false}},"s":{{"objs":{{"#map":[{objs}]}}}}}}]}}"##
    );
    let err = parse_pool_trace(&json).expect_err("population 4 over the ceiling must fail");
    assert!(err.contains("ceiling"), "{err}");
}

/// The reader's pool family, ceiling, container and DPL-born ordinal are the model's
/// (`dpbp_lifecycle.qnt` import, `pool_lifecycle` `poolContainer`/`born`; bead
/// dpaa2-controlplane-dla.3).
#[test]
fn pool_constants_are_the_model_facts() {
    let path = format!(
        "{}/../../models/families/dpbp_lifecycle.qnt",
        env!("CARGO_MANIFEST_DIR")
    );
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {path}: {e}"));
    let binding = format!("FAMILY = {}, CEILING = {CEILING}", POOL_FAMILY.name());
    assert!(
        text.lines()
            .any(|l| l.contains("import pool_lifecycle(") && l.contains(&binding)),
        "dpbp_lifecycle.qnt does not import pool_lifecycle with `{binding}`"
    );
    let def =
        |name| model_def("families/pool_lifecycle.qnt", name).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(
        def("poolContainer"),
        format!(
            "{{ fam: {}, num: {} }}",
            POOL_CONTAINER.0.variant_name(),
            POOL_CONTAINER.1
        )
    );
    assert_eq!(
        def("born"),
        format!("{{ fam: FAMILY, num: {BORN_ORDINAL} }}")
    );
}

/// A renamed state variable fails the decode by name, never reads as a refused step; the
/// value-less `.fail()` state still reads as refused (bead dpaa2-controlplane-dla.3).
#[test]
fn renamed_conv_fails_decode() {
    let json = load("dpbp_lifecycle::pool_lifecycle::censusRefusesAtCeilingTest");
    let mut root: serde_json::Value = serde_json::from_str(&json).unwrap();
    let state = root["states"][0].as_object_mut().unwrap();
    let v = state
        .remove("dpbp_lifecycle::pool_lifecycle::conv")
        .unwrap();
    state.insert("dpbp_lifecycle::pool_lifecycle::convRenamed".to_owned(), v);
    let err = parse_pool_trace(&root.to_string()).expect_err("a renamed variable must fail");
    assert!(err.contains("`conv`"), "{err}");
    let steps = parse_pool_trace(&json).unwrap();
    assert!(
        matches!(steps[3], PoolStep::Refused),
        "state 3 is the `.fail()` step"
    );
}
