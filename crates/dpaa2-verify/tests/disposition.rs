//! Refusal disposition over seeded fake-MC runs (trace-consolidation task 4.2; indicator-catalog
//! spec "Refusals match the catalog before filing findings"; ADR-0028): a refusal whose
//! entry witnesses match a catalog row records a sighting, and a novel one files a finding.

use std::cell::RefCell;
use std::rc::Rc;

use dpaa2_api::contract::fake::FakeBackend;
use dpaa2_api::contract::{JournalHandle, KernelControl, McControl, Recording};
use dpaa2_api::core::family::Family;
use dpaa2_api::core::model::{DpmacId, DprcId, ObjectRef};
use dpaa2_api::core::types::ConstructName;
use dpaa2_api::families::dpni::DpniCfg;
use dpaa2_api::plan::rollback::{ActuationRecord, RunJournal};
use dpaa2_trace::{Attempt, CaptureLog, Provenance};
use dpaa2_verify::board::adapter::{
    BindView, EndpointRef, MachineView, ObjRef, ObjView, ROOT_CONTAINER,
};
use dpaa2_verify::intent::catalog::Catalog;
use dpaa2_verify::intent::disposition::{Disposition, of_lifecycle, of_lift, of_orchestration};
use dpaa2_verify::intent::{conformance, lift, orchestration};

/// The pinned MC firmware (ADR-0004 §4).
const FW: &str = "10.39.0";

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

/// Synthetic answered attempts with the given family/verb pairs.
fn attempts(pairs: &[(&'static str, &'static str)]) -> Vec<Attempt> {
    let mut log = CaptureLog::new(Provenance::Synthetic);
    for (family, verb) in pairs {
        log.append([0; 64], [0; 64], family, verb);
    }
    log.drain_attempts()
}

/// The converge run with a dpseci create appended carrying `witnesses`, and its refusal.
fn seeded_dpseci(
    witnesses: &[(&'static str, &'static str)],
) -> (RunJournal, orchestration::Refusal) {
    let mut journal = converge_run();
    journal.append(
        ActuationRecord::DpseciCreated {
            object: ObjectRef::new(Family::Dpseci, 0),
            container: Some(ROOT_CONTAINER),
        },
        attempts(witnesses),
    );
    let refusal = orchestration::check(&orchestration::lift(&journal).steps)
        .expect_err("dpseci has no create pass");
    (journal, refusal)
}

#[test]
fn a_known_behavior_refusal_records_a_sighting_not_a_finding() {
    let (journal, refusal) = seeded_dpseci(&[("dprc", "get_res_ids")]);
    let Disposition::Sighting(s) = of_orchestration(&Catalog::load(), FW, &journal, &refusal)
    else {
        panic!("a catalogued witness must record a sighting");
    };
    assert_eq!(s.indicator, "dprc-get-res-ids-harness-only");
    assert_eq!(s.step, refusal.index);
    assert_eq!(s.fw, FW);
    assert_eq!(s.witness, ("dprc".to_owned(), "get_res_ids".to_owned()));
}

#[test]
fn a_novel_refusal_files_a_finding_with_its_prefix_and_reason() {
    let (journal, refusal) = seeded_dpseci(&[("dpseci", "create")]);
    let Disposition::Finding(f) = of_orchestration(&Catalog::load(), FW, &journal, &refusal) else {
        panic!("an uncatalogued refusal must file a finding");
    };
    assert_eq!(f.step, refusal.index);
    assert!(f.reason.contains("Unimplemented"), "{}", f.reason);
    assert!(f.action.contains("Dpseci"), "{}", f.action);
    assert_eq!(f.prefix.len(), refusal.admitted.len());
    assert_eq!(
        f.witnesses,
        vec![("dpseci".to_owned(), "create".to_owned())]
    );
}

/// The boot posture of `tests/conformance_replay.rs` with dpmac.3 already wired to dpni.99.
fn occupied_boot() -> MachineView {
    let r = |fam, num| ObjRef { fam, num };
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
    v.objs.insert(r(Family::Dpni, 99), boot_obj(Some(root)));
    let ep = |obj| EndpointRef { obj, port: 0 };
    v.edges
        .insert((ep(r(Family::Dpmac, 3)), ep(r(Family::Dpni, 99))));
    v
}

#[test]
fn an_all_chatter_lifecycle_refusal_records_a_chatter_sighting() {
    // The recorded run's records, re-appended with chatter attempts on the connect entry.
    let mut journal = RunJournal::new();
    for (i, record) in converge_run().iter().enumerate() {
        let witnesses = if i == 2 {
            attempts(&[("dpni", "open"), ("dpni", "get_api_version")])
        } else {
            Vec::new()
        };
        journal.append(*record, witnesses);
    }
    let steps = lift::lift(&journal).unwrap();
    let refusal = conformance::check(&occupied_boot(), &journal, &steps)
        .expect_err("the occupied dpmac flips step 2");
    let Disposition::Sighting(s) = of_lifecycle(&Catalog::load(), FW, &journal, &refusal) else {
        panic!("all-chatter witnesses must record a sighting");
    };
    assert_eq!(s.indicator, "restool-bracketing-chatter");
    assert_eq!(s.step, 2);
    assert_eq!(s.witness, ("dpni".to_owned(), "open".to_owned()));
}

#[test]
fn an_unliftable_entry_files_a_finding_with_the_lift_prefix() {
    let mut journal = converge_run();
    let dprc = DprcId::new(2);
    journal.append(ActuationRecord::DprcCreated { dprc }, Vec::new());
    let stop = lift::lift(&journal).expect_err("a dprc create does not lift");
    let Disposition::Finding(f) = of_lift(&Catalog::load(), FW, &journal, &stop) else {
        panic!("an unliftable entry must file a finding");
    };
    assert_eq!(f.step, 4);
    assert_eq!(f.prefix.len(), stop.steps.len());
    assert_eq!(f.prefix.len(), 4);
    assert_eq!(f.reason, stop.cause.to_string());
    assert_eq!(f.witnesses, vec![]);
}
