//! Offline triage of journal witnesses (trace-consolidation task 5.2; trace-conformance spec
//! "A refused step is dispositioned, never a CI gate" and "Admitted traces promote into the
//! gating replay corpus"; ADR-0025 §3/§4, ADR-0028; bead dpaa2-controlplane-4dy6.15): an
//! admitted fake run promotes and replays green, a catalogued refusal writes a sighting, and a
//! novel one writes a finding, every class an `Ok` triage.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use dpaa2_api::contract::fake::FakeBackend;
use dpaa2_api::contract::{JournalHandle, KernelControl, McControl, Recording};
use dpaa2_api::core::family::Family;
use dpaa2_api::core::model::{DpmacId, DprcId};
use dpaa2_api::core::types::ConstructName;
use dpaa2_api::families::dpni::DpniCfg;
use dpaa2_api::plan::rollback::{ActuationRecord, RunJournal};
use dpaa2_trace::{Attempt, CaptureLog, Provenance};
use dpaa2_verify::board::adapter::{
    BindView, EndpointRef, MachineView, ObjRef, ObjView, ROOT_CONTAINER,
};
use dpaa2_verify::intent::promotion::{PromotedTrace, replay};
use dpaa2_verify::intent::triage::{Class, Request, Triage, triage};
use dpaa2_verify::intent::witness;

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

/// The boot posture with dpmac.3 already wired to dpni.99, so the connect refuses.
fn occupied_boot() -> MachineView {
    let mut v = boot();
    let root = r(Family::Dprc, ROOT_CONTAINER.into_inner());
    v.objs.insert(
        r(Family::Dpni, 99),
        ObjView {
            parent: Some(root),
            plugged: true,
            bus_visible: true,
            bind: BindView::Unbound,
            link_up: false,
        },
    );
    let ep = |obj| EndpointRef { obj, port: 0 };
    v.edges
        .insert((ep(r(Family::Dpmac, 3)), ep(r(Family::Dpni, 99))));
    v
}

/// The 4-row converge run: create dpni, create dpbp, connect to dpmac.3, bind.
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

fn attempts(pairs: &[(&'static str, &'static str)]) -> Vec<Attempt> {
    let mut log = CaptureLog::new(Provenance::Synthetic);
    for (family, verb) in pairs {
        log.append([0; 64], [0; 64], family, verb);
    }
    log.drain_attempts()
}

/// A fresh scratch dir holding `journal`'s witness, plus empty `out/` and `corpus/` paths.
fn scratch(case: &str, journal: &RunJournal) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("triage-{case}"));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("corpus")).unwrap();
    let text = witness::to_json(Provenance::ObservedFake, journal).unwrap();
    std::fs::write(dir.join("journal.json"), text).unwrap();
    dir
}

fn run(dir: &Path, init: &MachineView) -> Result<Triage, String> {
    triage(&Request {
        witness: &dir.join("journal.json"),
        init,
        name: "triageRun1".into(),
        date: "2026-11-30",
        out: &dir.join("out"),
        corpus: &dir.join("corpus"),
    })
}

/// `triage.json` parses back to the returned summary.
fn assert_summary(dir: &Path, t: &Triage) {
    let text = std::fs::read_to_string(dir.join("out/triage.json")).unwrap();
    let back: Triage = serde_json::from_str(&text).expect("triage.json parses back");
    assert_eq!(&back, t);
    assert_eq!(back.schema, "dpaa2-verify/triage/v1");
}

#[test]
fn an_admitted_witness_promotes_once_and_replays_green() {
    let dir = scratch("admitted", &converge_run());
    let t = run(&dir, &boot()).expect("an admitted run triages");
    assert_eq!(t.class, Class::Admitted);
    assert_eq!((t.steps, t.refusing_step), (4, None));
    assert_eq!(t.artifact, dir.join("corpus/triageRun1.json"));
    assert_summary(&dir, &t);

    let trace = PromotedTrace::parse(&std::fs::read_to_string(&t.artifact).unwrap()).unwrap();
    replay(&trace).expect("the promoted trace replays green");

    let err = run(&dir, &boot()).expect_err("a second promotion under one name");
    assert!(err.contains("triageRun1.json"), "{err}");
}

#[test]
fn a_catalogued_refusal_writes_a_sighting_and_no_finding() {
    // The converge records, re-appended with chatter attempts on the connect entry.
    let mut journal = RunJournal::new();
    for (i, record) in converge_run().iter().enumerate() {
        let witnesses = if i == 2 {
            attempts(&[("dpni", "open"), ("dpni", "get_api_version")])
        } else {
            Vec::new()
        };
        journal.append(*record, witnesses);
    }
    let dir = scratch("sighting", &journal);
    let t = run(&dir, &occupied_boot()).expect("a sighting is a triage outcome");
    assert_eq!(t.class, Class::Sighting);
    assert_eq!(t.refusing_step, Some(2));
    assert_eq!(t.indicator.as_deref(), Some("restool-bracketing-chatter"));
    assert_eq!(t.artifact, dir.join("out/sighting.cue"));
    assert_summary(&dir, &t);

    let cue = std::fs::read_to_string(&t.artifact).unwrap();
    for needle in [
        "`restool-bracketing-chatter`",
        "fw: \"10.39.0\"",
        "2026-11-30",
        "id:         \"triage-sighting/journal@A0\"",
        "anchor:     \"\\\"verb\\\": \\\"open\\\"\"",
    ] {
        assert!(cue.contains(needle), "{needle} missing from:\n{cue}");
    }
    assert!(!dir.join("out/finding.json").exists());
    assert!(
        std::fs::read_dir(dir.join("corpus"))
            .unwrap()
            .next()
            .is_none()
    );
}

#[test]
fn a_novel_refusal_writes_a_finding_not_an_error() {
    let mut journal = converge_run();
    journal.append(
        ActuationRecord::DprcCreated {
            dprc: DprcId::new(2),
        },
        Vec::new(),
    );
    let dir = scratch("finding", &journal);
    let t = run(&dir, &boot()).expect("a finding is a triage outcome");
    assert_eq!(t.class, Class::Finding);
    assert_eq!((t.steps, t.refusing_step), (5, Some(4)));
    assert_eq!(t.artifact, dir.join("out/finding.json"));
    assert_summary(&dir, &t);

    let f: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&t.artifact).unwrap()).unwrap();
    assert_eq!(f["step"], 4);
    assert_eq!(f["prefix"].as_array().unwrap().len(), 4);
    assert!(f["action"].as_str().unwrap().contains("DprcCreated"), "{f}");
    assert_ne!(f["reason"].as_str().unwrap(), "");
    assert_eq!(
        f["witness"].as_str(),
        dir.join("journal.json").to_str(),
        "the witness file is the evidence citation"
    );
    assert!(!dir.join("out/sighting.cue").exists());
}

#[test]
fn an_unreadable_witness_is_an_operational_error() {
    let dir = scratch("unreadable", &converge_run());
    std::fs::write(dir.join("journal.json"), "{}").unwrap();
    assert!(run(&dir, &boot()).is_err());
    assert!(!dir.join("out/triage.json").exists());
}
