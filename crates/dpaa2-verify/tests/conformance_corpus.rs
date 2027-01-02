//! The frozen conformance corpus gate (trace-consolidation task 5.1; trace-conformance spec
//! "Admitted traces promote into the gating replay corpus", both scenarios; ADR-0025 §4): every
//! promoted trace under `data/dpaa2/lx2160a/conformance/` (ADR-0026) replays green with its
//! verdict re-derived, the fake-MC converge run regenerates byte for byte, and a seeded refusal
//! or verdict drift fails naming the trace and the step. The `_fixtures/` subdirectory holds
//! the kitchen-sink and refusal files the CUE `#PromotedTrace` schema vets too; the corpus walk
//! skips it.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use dpaa2_api::contract::fake::FakeBackend;
use dpaa2_api::contract::{JournalHandle, KernelControl, McControl, Recording};
use dpaa2_api::core::family::Family;
use dpaa2_api::core::model::DpmacId;
use dpaa2_api::core::types::ConstructName;
use dpaa2_api::families::dpni::DpniCfg;
use dpaa2_api::plan::rollback::RunJournal;
use dpaa2_trace::Provenance;
use dpaa2_verify::board::adapter::{BindView, MachineView, ObjRef, ObjView, ROOT_CONTAINER};
use dpaa2_verify::intent::promotion::{PromotedTrace, promote, replay};
use serde_json::{Value, json};

const FAKE_RUN: &str = "fakeConvergeRun1";

fn corpus_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../data/dpaa2/lx2160a/conformance")
}

fn r(fam: Family, num: u32) -> ObjRef {
    ObjRef { fam, num }
}

/// The boot posture of `tests/conformance_replay.rs`.
fn boot() -> MachineView {
    let root = r(Family::Dprc, ROOT_CONTAINER.into_inner());
    let boot_obj = |parent| ObjView {
        parent,
        plugged: true,
        bus_visible: true,
        bind: BindView::Unbound,
        link_up: false,
    };
    let mut v = MachineView::default();
    v.objs.insert(r(Family::Dprc, 0), boot_obj(None));
    v.objs.insert(root, boot_obj(Some(r(Family::Dprc, 0))));
    for fam in [Family::Dpmac, Family::Dpmcp, Family::Dpbp, Family::Dpcon] {
        v.objs.insert(r(fam, 3), boot_obj(Some(root)));
    }
    v
}

/// The 4-row converge run of `tests/conformance_replay.rs`: create dpni, create dpbp, connect
/// to dpmac.3, bind.
fn converge_run() -> RunJournal {
    let journal: JournalHandle = Rc::new(RefCell::new(RunJournal::new()));
    let backend = Recording::new(FakeBackend::new(), Rc::clone(&journal))
        .with_root(FakeBackend::DEFAULT_ROOT);
    let lbl = ConstructName::from("port");
    let dpni = backend.create_dpni(&lbl, &DpniCfg::defaults()).unwrap();
    backend.dpbp_create(None, &lbl).unwrap();
    backend.connect(dpni, DpmacId::new(3)).unwrap();
    backend.bind(dpni).unwrap();
    journal.borrow().clone()
}

fn corpus() -> Vec<(PathBuf, PromotedTrace)> {
    let mut found: Vec<_> = std::fs::read_dir(corpus_dir())
        .expect("data/dpaa2/lx2160a/conformance")
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "json"))
        .collect();
    found.sort();
    found
        .into_iter()
        .map(|path| {
            let text = std::fs::read_to_string(&path).expect("read trace");
            let trace =
                PromotedTrace::parse(&text).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
            (path, trace)
        })
        .collect()
}

fn fake_run_json() -> Value {
    let path = corpus_dir().join(format!("{FAKE_RUN}.json"));
    serde_json::from_str(&std::fs::read_to_string(path).expect("read trace")).unwrap()
}

fn reparse(v: &Value) -> PromotedTrace {
    PromotedTrace::parse(&v.to_string()).expect("the mutated trace still parses")
}

#[test]
fn every_frozen_trace_replays_green() {
    let corpus = corpus();
    assert!(!corpus.is_empty(), "the frozen corpus may never be empty");
    for (path, trace) in &corpus {
        assert_eq!(
            path.file_stem().and_then(|s| s.to_str()),
            Some(trace.name().as_str()),
            "a corpus file is named after its trace"
        );
        if let Err(e) = replay(trace) {
            panic!("{e}");
        }
    }
}

#[test]
fn the_fake_converge_run_regenerates_byte_for_byte() {
    let trace = promote(
        FAKE_RUN.into(),
        Provenance::ObservedFake,
        &boot(),
        &converge_run(),
    )
    .expect("the converged run admits");
    assert_eq!(trace.steps(), 4);
    assert_pinned(
        &corpus_dir().join(format!("{FAKE_RUN}.json")),
        &trace.to_json().unwrap(),
    );
}

/// Fails with a `regen:` hint when the pinned file differs from `fresh`.
fn assert_pinned(path: &Path, fresh: &str) {
    if std::fs::read_to_string(path).ok().as_deref() != Some(fresh) {
        let out = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(path.file_name().unwrap());
        std::fs::write(&out, fresh).unwrap();
        panic!("regen: cp {} {}", out.display(), path.display());
    }
}

/// Every corner of the v1 format: each record variant, provenance, bind form, and outcome
/// form, and verdict rows with and without unknowns. Never replayed; the CUE gate vets the
/// same pinned bytes, so a DTO change the schema misses fails one side.
#[test]
fn the_kitchen_sink_pins_every_dto_corner() {
    let o = |fam: &str, num: u32| json!({"fam": fam, "num": num});
    let obj = |obj, parent, bind| json!({"obj": obj, "parent": parent, "plugged": true, "bus_visible": false, "bind": bind, "link_up": true});
    let attempt = |seq: u64, outcome, provenance| json!({"seq": seq, "command": "0a".repeat(64), "outcome": outcome, "family": "dpni", "verb": "create", "provenance": provenance});
    let entry = |record, attempts| json!({"record": record, "attempts": attempts});
    let step =
        |index: u64, unknowns| json!({"index": index, "action": "Act", "unknowns": unknowns});
    let v = json!({
        "schema": "dpaa2-verify/promoted-trace/v1",
        "name": "kitchen_sink",
        "provenance": "synthetic",
        "init": [
            obj(o("Dprc", 1), Value::Null, "Unbound"),
            obj(o("Dpni", 1), o("Dprc", 1), "Kernel"),
            obj(o("Dpni", 2), o("Dprc", 1), "Vfio"),
        ],
        "edges": [[{"obj": o("Dpni", 1), "port": 0}, {"obj": o("Dpsw", 1), "port": 2}]],
        "journal": [
            entry(json!({"DpniCreated": {"dpni": 1, "container": null}}), json!([
                attempt(0, json!({"Answered": "5c".repeat(64)}), "observed-live"),
                attempt(1, json!({"Refused": {"errno": -16}}), "observed-fake"),
                attempt(2, json!({"Answered": "00".repeat(64)}), "decoded-corpus"),
            ])),
            entry(json!({"DprcCreated": {"dprc": 2}}), json!([])),
            entry(json!({"PoolObjectCreated": {"object": o("Dpbp", 1), "container": 2}}), json!([])),
            entry(json!({"DpseciCreated": {"object": o("Dpseci", 1), "container": null}}), json!([])),
            entry(json!({"DpswCreated": {"object": o("Dpsw", 1), "container": 2}}), json!([])),
            entry(json!({"DpdmuxCreated": {"object": o("Dpdmux", 1), "container": null}}), json!([])),
            entry(json!({"Connected": {"ancestor": 1, "dpni": 1, "peer": o("Dpmac", 3)}}), json!([])),
            entry(json!({"SwitchPortConnected": {"ancestor": 1, "dpsw": o("Dpsw", 1), "ifx": 2, "peer": o("Dpni", 2)}}), json!([])),
            entry(json!({"DpniBound": {"dpni": 1}}), json!([])),
            entry(json!({"DprcBound": {"dprc": 2}}), json!([])),
        ],
        "verdict": {
            "lifecycle": [step(0, json!(["Plugged"])), step(1, json!([]))],
            "orchestration": [step(0, json!([])), step(1, json!(["Verdict", "Containment"]))],
        }
    });
    let trace = PromotedTrace::parse(&v.to_string()).expect("the kitchen sink parses");
    assert_pinned(
        &corpus_dir().join("_fixtures/kitchen_sink.json"),
        &trace.to_json().unwrap(),
    );
}

/// The refusal fixtures the CUE gate refuses too: one file, both validators.
#[test]
fn every_shared_refusal_fixture_fails_the_parse() {
    let mut found: Vec<_> = std::fs::read_dir(corpus_dir().join("_fixtures"))
        .expect("conformance/_fixtures")
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.extension().is_some_and(|x| x == "json")
                && p.file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| n.starts_with("refuse_"))
        })
        .collect();
    found.sort();
    assert!(!found.is_empty(), "the refusal fixtures went missing");
    for path in found {
        let text = std::fs::read_to_string(&path).expect("read fixture");
        assert!(
            PromotedTrace::parse(&text).is_err(),
            "{} parses",
            path.display()
        );
    }
}

/// Scenario "A regression on a frozen trace fails the build": an occupied dpmac.3 in the init
/// view makes the re-derived connect refuse at step 2.
#[test]
fn a_seeded_refusal_names_the_trace_and_the_step() {
    let mut v = fake_run_json();
    let init = v["init"].as_array_mut().unwrap();
    init.push(json!({
        "obj": {"fam": "Dpni", "num": 99},
        "parent": {"fam": "Dprc", "num": 1},
        "plugged": true,
        "bus_visible": true,
        "bind": "Unbound",
        "link_up": false
    }));
    v["edges"] = json!([[
        {"obj": {"fam": "Dpmac", "num": 3}, "port": 0},
        {"obj": {"fam": "Dpni", "num": 99}, "port": 0}
    ]]);

    let err = replay(&reparse(&v)).expect_err("the occupied dpmac refuses");
    assert_eq!((err.trace.as_str(), err.step), (FAKE_RUN, 2));
    let shown = err.to_string();
    assert!(
        shown.starts_with("frozen trace `fakeConvergeRun1` fails replay at step 2: lifecycle"),
        "{shown}"
    );
}

/// Rule 6: a recorded verdict the re-derivation disagrees with fails, though every step admits.
#[test]
fn a_recorded_verdict_drift_names_the_trace_and_the_step() {
    let mut v = fake_run_json();
    v["verdict"]["lifecycle"][3]["unknowns"]
        .as_array_mut()
        .unwrap()
        .pop();

    let err = replay(&reparse(&v)).expect_err("the recorded unknowns drift");
    assert_eq!((err.trace.as_str(), err.step), (FAKE_RUN, 3));
    let shown = err.to_string();
    assert!(
        shown.starts_with(
            "frozen trace `fakeConvergeRun1` fails replay at step 3: lifecycle verdict drifts"
        ),
        "{shown}"
    );
}

#[test]
fn an_unknown_field_fails_the_parse() {
    let mut v = fake_run_json();
    v["journal"][0]["extra"] = json!(1);
    assert!(PromotedTrace::parse(&v.to_string()).is_err());
}
