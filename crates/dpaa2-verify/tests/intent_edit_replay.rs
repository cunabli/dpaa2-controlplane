//! The edit-alphabet MBT replay CI rung (task 6.7): every committed `editsSweep*` trace
//! (frozen by `pnpm model:freeze-edits` from the `stepTomlSpellable` step of
//! `models/intent/edits.qnt`) drives the model's own converge through the shipped
//! `dpaa2-config` parser and the Rust `converge_match`, and the board is diffed against
//! the model's. The leg covers what operator TOML spells: an anchored dpni at the root
//! (design D5 row 1; matcher-unification) and an unanchored unwired dpni at the root
//! (design D5 row 3; matcher-unification). An edit clause the model has and Rust forgot
//! — a rename the parser drops, a config the projection loses — fails here loudly.
//!
//! At each `converge`→`perturb` transition (one `convergeStep`): the pre-state's intent is
//! RENDERED as TOML, parsed with `dpaa2_config::parse_str`, projected into
//! [`MatchObject`]s, and `converge_match`'d against the decoded pre-state board; the result
//! must equal the decoded post-state board. At each synced (`perturb`) state the four
//! identity laws are asserted with that state's `touched`/`preBoard`, mirroring the model's
//! `identityLaws`.
//!
//! TOML mapping (transcribed as intent-layer task 6.5 did; it holds for the step's
//! dpni-only output):
//! - anchored `{anchor:{N}}` → `[port.<name>]` on `dpmac.N`, a fixed valid rate, the
//!   reserved kernel tenant; `renamed = { from }` when the model stamped one. The model's
//!   config int maps to [`ConfigFacet::Anchored`] (which carries no attribute), so the port
//!   carries no config beyond its anchor — the anchored-config repair is invisible to this
//!   diff (a documented ceiling, `edits_itf.rs`).
//! - unanchored → `[link.<name>]` between the kernel and the declared far tenant
//!   `cfg0`/`cfg1` per the config int, both declared minimally in the preamble; `renamed`
//!   when stamped. The parser preserves the declared end order (`interface_a`,
//!   `interface_b`) — it does NOT canonicalize link ends (`dpaa2-config` `convert_link`) —
//!   so the projection reads ends `(kernel, cfgN)`, byte-for-byte the board decode's order.
//! - handles: the model's id → `Handle::new(id)`; a created object appears at the pre
//!   board's `max+1`, exactly as the Rust `apply` mints it. This alignment is safe ONLY
//!   because strict alternation yields ≤1 create per `convergeStep` — asserted per step
//!   below, so a future multi-create alphabet fails loudly here rather than flaking.
//!
//! The port's rate and kernel tenant are not model facts: the model object carries neither, and
//! the projection drops both. Rendering one anchor per port is checked on every run: a model
//! object with more anchors fails the rendered-and-parsed equality (bead
//! dpaa2-controlplane-dla.3).

use std::collections::BTreeSet;
use std::fmt::Write as _;

use dpaa2_api::core::family::Family;
use dpaa2_api::core::types::ConstructName;
use dpaa2_api::intent::Intent;
use dpaa2_api::intent::compiled::Container;
use dpaa2_api::plan::matcher::{
    BoardObject, ConfigFacet, MatchObject, MatchVerdict, converge as converge_match, match_board,
};
use dpaa2_verify::intent::edits_itf::{EditState, Phase, parse_edits_trace, sound_plan};

/// Every committed edit-alphabet trace under `models/traces/intent/`.
const TRACES: &[&str] = &["editsSweep1", "editsSweep2", "editsSweep3"];

fn load(file: &str) -> String {
    let path = format!(
        "{}/../../models/traces/intent/{file}.itf.json",
        env!("CARGO_MANIFEST_DIR")
    );
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {path}: {e}"))
}

// ---- the model's cone helpers, reimplemented locally (matcher.rs test-local twins) ----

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

fn frame_law(
    pre: &BTreeSet<BoardObject>,
    post: &BTreeSet<BoardObject>,
    touched: &BTreeSet<ConstructName>,
) -> bool {
    outside_cone(pre, touched) == outside_cone(post, touched)
}

/// renameSelfNeutralizes (`match.qnt`, decision 10): after one converge, the same intent
/// re-matches with an empty `renamed` set.
fn rename_self_neutralizes(intent: &BTreeSet<MatchObject>, board: &BTreeSet<BoardObject>) -> bool {
    match match_board(&converge_match(intent, board), intent) {
        MatchVerdict::Ok(plan) => plan.renamed.is_empty(),
        MatchVerdict::Refused(_) => false,
    }
}

// ---- the intent → TOML → parse → project round trip (the parser under test) ----

/// The config ints an unanchored object can carry (`edits.qnt` `CONFIGS`), one far tenant
/// `cfgN` each; checked against the model text (bead dpaa2-controlplane-dla.3).
const CONFIGS: [i64; 2] = [0, 1];

#[test]
fn far_tenants_are_the_model_configs() {
    let ints: Vec<String> = CONFIGS.iter().map(i64::to_string).collect();
    assert_eq!(
        dpaa2_verify::itf::model_def("intent/edits.qnt", "CONFIGS")
            .unwrap_or_else(|e| panic!("{e}")),
        format!("Set({})", ints.join(", "))
    );
}

/// Renders a decoded model intent as an operator TOML document — anchored objects as
/// `[port]` tables, unanchored as `[link]` tables (the task-6.5 transcription).
fn render_toml(intent: &BTreeSet<MatchObject>) -> String {
    let mut s = String::from("[intent]\nschema = 1\n");
    for n in CONFIGS {
        let _ = write!(
            s,
            "\n[tenant.cfg{n}]\ndataplane = \"userspace-poll\"\nmax_cores = 16\n"
        );
    }
    for o in intent {
        let rename = o
            .from
            .as_ref()
            .map_or_default(|f| format!("renamed = {{ from = \"{f}\" }}\n"));
        if let Some(dpmac) = o.anchor.iter().next() {
            let _ = write!(
                s,
                "\n[port.{}]\ndpmac = \"{dpmac}\"\nrate = 10000\ntenant = \"kernel\"\n{rename}",
                o.name
            );
        } else {
            let ConfigFacet::Link { ends } = &o.config else {
                unreachable!("an unanchored edit object is a link facet (edits_itf.rs)");
            };
            let _ = write!(
                s,
                "\n[link.{}]\ninterface_a = \"{}\"\ninterface_b = \"{}\"\n{rename}",
                o.name, ends.0, ends.1
            );
        }
    }
    s
}

/// Projects a parsed [`Intent`] into the matcher's [`MatchObject`] world — the same facet
/// mapping `edits_itf.rs` decodes the board with, so the two agree byte-for-byte.
fn project(intent: &Intent) -> BTreeSet<MatchObject> {
    let ports = intent.ports.iter().map(|p| MatchObject {
        family: Family::Dpni,
        name: p.name.clone(),
        row: 0,
        container: Container::Root,
        anchor: BTreeSet::from([p.dpmac]),
        peer: None,
        config: ConfigFacet::Anchored,
        from: p.renamed.clone(),
    });
    let links = intent.links.iter().map(|l| MatchObject {
        family: Family::Dpni,
        name: l.name.clone(),
        row: 0,
        container: Container::Root,
        anchor: BTreeSet::new(),
        peer: None,
        config: ConfigFacet::Link {
            // The matcher facet keys ends by tenant NAME (task 4b.1, unchanged);
            // resolve each `TenantRef` end to the name it stands for.
            ends: (l.interface_a.resolved(), l.interface_b.resolved()),
        },
        from: l.renamed.clone(),
    });
    ports.chain(links).collect()
}

/// The decoded pre-state intent, round-tripped through the shipped parser.
fn parse_and_project(state: &EditState) -> BTreeSet<MatchObject> {
    let toml = render_toml(&state.intent);
    // A parser refusal of a model-legal TOML IS the harness firing — first suspect the
    // mapping (render_toml/project), not the parser.
    let intent = dpaa2_config::parse_str(&toml)
        .unwrap_or_else(|e| panic!("parser refused a model-legal intent: {e}\n---\n{toml}"));
    project(&intent)
}

#[test]
fn edit_traces_replay_green() {
    for file in TRACES {
        let states = parse_edits_trace(&load(file)).unwrap_or_else(|e| panic!("{file}: {e}"));
        assert!(states.len() >= 3, "{file}: a trace with no transitions");

        for (i, pair) in states.windows(2).enumerate() {
            let (pre, post) = (&pair[0], &pair[1]);

            // Synced-state laws (mirroring identityLaws): assert at each perturb state.
            if pre.phase == Phase::Perturb {
                assert_laws(file, i, pre);
            }

            // A convergeStep transition: converge the parsed intent against the pre board.
            if pre.phase != Phase::Converge {
                continue;
            }
            let parsed = parse_and_project(pre);
            assert_eq!(
                parsed, pre.intent,
                "{file} state {i}: the rendered+parsed intent lost or altered a construct"
            );

            // Strict alternation yields ≤1 create per convergeStep; the handle alignment
            // (created at max+1) is safe only under it — assert it so a future
            // multi-create alphabet fails here loudly.
            if let MatchVerdict::Ok(plan) = match_board(&pre.board, &parsed) {
                assert!(
                    plan.created.len() <= 1,
                    "{file} state {i}: {} creates in one convergeStep — the max+1 handle \
                     alignment is no longer safe",
                    plan.created.len()
                );
            }

            let computed = converge_match(&parsed, &pre.board);
            assert_eq!(
                computed, post.board,
                "{file} state {i}: Rust converge diverges from the model's frozen board"
            );
        }

        // The final state is synced too; the window loop stops before it.
        if let Some(last) = states.last()
            && last.phase == Phase::Perturb
        {
            assert_laws(file, states.len() - 1, last);
        }
    }
}

/// The four identity laws at a synced state (`edits.qnt` `identityLaws`).
fn assert_laws(file: &str, i: usize, s: &EditState) {
    let once = converge_match(&s.intent, &s.board);
    assert_eq!(
        converge_match(&s.intent, &once),
        once,
        "{file} state {i}: convergeIdempotent"
    );
    assert!(
        frame_law(&s.pre_board, &s.board, &s.touched),
        "{file} state {i}: frameLaw over cone {:?}",
        s.touched
    );
    assert!(
        rename_self_neutralizes(&s.intent, &s.board),
        "{file} state {i}: renameSelfNeutralizes"
    );
    if let MatchVerdict::Ok(plan) = match_board(&once, &s.intent)
        && let Err(e) = sound_plan(&once, &s.intent, &plan)
    {
        panic!("{file} state {i}: matchInjective: {e}");
    }
}

#[test]
fn replay_detects_a_diverging_board() {
    // Mutating a decoded intent under a frozen board must break the diff: emptying the
    // intent at a convergeStep whose result is non-empty removes every object, so the
    // converge no longer reproduces the frozen board — the comparator must catch it.
    let states = parse_edits_trace(&load("editsSweep1")).expect("parse");
    let step = states
        .windows(2)
        .find(|w| w[0].phase == Phase::Converge && !w[1].board.is_empty())
        .expect("a convergeStep with a non-empty result");
    let mutated = BTreeSet::new(); // the intent with every construct forgotten
    assert_ne!(
        converge_match(&mutated, &step[0].board),
        step[1].board,
        "a forgotten intent must diverge from the frozen board"
    );
}

#[test]
fn replay_refuses_a_trace_missing_an_object_key() {
    // A stale trace that lacks a model field must fail to decode, never read a default.
    let trace: serde_json::Value = serde_json::from_str(&load("editsSweep1")).expect("json");
    let position = trace["states"]
        .as_array()
        .expect("states")
        .iter()
        .position(|s| !s["intent"]["#set"].as_array().expect("set").is_empty())
        .expect("a state with an intent object");
    for key in ["row", "container", "peer"] {
        let mut stale = trace.clone();
        stale["states"][position]["intent"]["#set"][0]
            .as_object_mut()
            .expect("intent object")
            .remove(key);
        let error =
            parse_edits_trace(&stale.to_string()).expect_err("a missing key must not decode");
        assert!(error.contains(key), "{key}: {error}");
    }
}

/// Each trace on its own reaches a converge with a non-empty result and an intent
/// object, the states the two tests above look up in `editsSweep1`, so one re-frozen
/// trace going empty fails by name (bead dpaa2-controlplane-qhb).
#[test]
fn each_edit_trace_keeps_its_reach() {
    for file in TRACES {
        let states = parse_edits_trace(&load(file)).unwrap_or_else(|e| panic!("{file}: {e}"));
        assert!(
            states
                .windows(2)
                .any(|w| w[0].phase == Phase::Converge && !w[1].board.is_empty()),
            "{file} no longer reaches a convergeStep with a non-empty result"
        );
        assert!(
            states.iter().any(|s| !s.intent.is_empty()),
            "{file} no longer reaches a state with an intent object"
        );
    }
}

/// Every trace under `models/traces/intent/` that starts with `editsSweep` is listed, so a newly frozen
/// trace cannot go unreplayed (bead dpaa2-controlplane-dla.3).
#[test]
fn every_committed_trace_is_listed() {
    let dir = format!("{}/../../models/traces/intent", env!("CARGO_MANIFEST_DIR"));
    let on_disk: BTreeSet<String> = std::fs::read_dir(&dir)
        .unwrap_or_else(|e| panic!("read {dir}: {e}"))
        .filter_map(Result::ok)
        .filter_map(|e| e.file_name().into_string().ok())
        .filter_map(|n| n.strip_suffix(".itf.json").map(str::to_owned))
        .filter(|n| n.starts_with("editsSweep"))
        .collect();
    for file in TRACES {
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
