//! The orchestration step relation over a lifted fake-MC run (trace-consolidation task 3.2;
//! trace-conformance spec "Conformance re-runs the step relation over the lifted trace";
//! ADR-0025 §2): the converged run projects to its creates with the edge and bind skipped
//! typed, admits with its honest-unknown conjuncts named, and a seeded dpseci create refuses.

use std::cell::RefCell;
use std::rc::Rc;

use dpaa2_api::contract::fake::FakeBackend;
use dpaa2_api::contract::{JournalHandle, KernelControl, McControl, Recording};
use dpaa2_api::core::family::Family;
use dpaa2_api::core::model::{DpmacId, ObjectRef};
use dpaa2_api::core::types::ConstructName;
use dpaa2_api::families::dpni::DpniCfg;
use dpaa2_api::plan::rollback::{ActuationRecord, RunJournal};
use dpaa2_verify::board::adapter::ROOT_CONTAINER;
use dpaa2_verify::intent::orchestration::{
    OrchAction, RefusalReason, UnknownConjunct as U, check, lift,
};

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

#[test]
fn the_converged_run_projects_and_admits_with_named_unknowns() {
    let journal = converge_run();
    let proj = lift(&journal);

    let actions: Vec<_> = proj.steps.iter().map(|s| (s.index, s.action)).collect();
    assert_eq!(
        actions,
        vec![
            (0, OrchAction::DoCreate(Family::Dpni)),
            (1, OrchAction::DoCreate(Family::Dpbp)),
        ]
    );
    let skipped: Vec<_> = proj.skipped.iter().map(|s| s.index).collect();
    assert_eq!(
        skipped,
        vec![2, 3],
        "the edge and the bind are projected out"
    );
    assert!(matches!(
        proj.skipped[0].record,
        ActuationRecord::Connected { .. }
    ));
    assert!(matches!(
        proj.skipped[1].record,
        ActuationRecord::DpniBound { .. }
    ));

    let adm = check(&proj.steps).expect("the converged run admits");
    let unknowns: Vec<_> = adm.steps.iter().map(|s| s.unknowns.clone()).collect();
    assert_eq!(
        unknowns,
        vec![
            vec![
                U::Verdict,
                U::Status(Family::Dpni),
                U::Pending(Family::Dpni),
                U::Refused(Family::Dpni),
                U::Companion,
                U::Containment,
                U::UnimplementedPending,
            ],
            vec![
                U::Verdict,
                U::Status(Family::Dpbp),
                U::Pending(Family::Dpbp),
                U::Refused(Family::Dpbp),
                U::Containment,
                U::PoolBudget,
                U::GlobalBudget,
                U::UnimplementedPending,
            ],
        ],
        "each step names exactly the conjuncts the journal never witnesses",
    );
}

#[test]
fn a_seeded_dpseci_create_refuses_as_unimplemented() {
    let mut journal = converge_run();
    journal.append(
        ActuationRecord::DpseciCreated {
            object: ObjectRef::new(Family::Dpseci, 0),
            container: Some(ROOT_CONTAINER),
        },
        Vec::new(),
    );
    let refusal = check(&lift(&journal).steps).expect_err("dpseci has no create pass");
    assert_eq!(refusal.index, 4);
    assert_eq!(refusal.action, OrchAction::DoCreate(Family::Dpseci));
    assert!(matches!(
        refusal.reason,
        RefusalReason::Unimplemented {
            fam: Family::Dpseci,
            ..
        }
    ));
    assert_eq!(refusal.admitted.len(), 2, "the admitted prefix survives");
    let text = refusal.to_string();
    assert!(
        text.contains("dpseci") && text.contains("Unimplemented"),
        "{text}"
    );
}
