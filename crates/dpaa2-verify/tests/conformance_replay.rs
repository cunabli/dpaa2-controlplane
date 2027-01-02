//! The step relation over a lifted fake-MC run (trace-consolidation task 3.1; trace-conformance
//! spec "Conformance re-runs the step relation over the lifted trace", both scenarios;
//! ADR-0025 §2): the converged run admits step by step with its honest-unknown conjuncts
//! named, and a seeded verdict flip refuses at the step whose re-derived guard is false.

use std::cell::RefCell;
use std::rc::Rc;

use dpaa2_api::contract::fake::FakeBackend;
use dpaa2_api::contract::{JournalHandle, KernelControl, McControl, Recording};
use dpaa2_api::core::family::Family;
use dpaa2_api::core::model::DpmacId;
use dpaa2_api::core::types::ConstructName;
use dpaa2_api::families::dpni::DpniCfg;
use dpaa2_api::plan::rollback::RunJournal;
use dpaa2_verify::board::adapter::{
    BindView, EndpointRef, MachineView, ObjRef, ObjView, ROOT_CONTAINER,
};
use dpaa2_verify::intent::conformance::{RefusalReason, UnknownConjunct, check};
use dpaa2_verify::intent::lift::lift;

fn r(fam: Family, num: u32) -> ObjRef {
    ObjRef { fam, num }
}

fn root() -> ObjRef {
    r(Family::Dprc, ROOT_CONTAINER.into_inner())
}

/// The boot posture the run assumes (`initWiredAt`-shaped, `models/core/machine.qnt`):
/// mc.global, the root container under it, dpmac.3, and one dpmcp/dpbp/dpcon each under the
/// root for the dpni census draw.
fn boot() -> MachineView {
    let boot_obj = |parent| ObjView {
        parent,
        plugged: true,
        bus_visible: true,
        bind: BindView::Unbound,
        link_up: false,
    };
    let mut v = MachineView::default();
    v.objs.insert(r(Family::Dprc, 0), boot_obj(None));
    v.objs.insert(root(), boot_obj(Some(r(Family::Dprc, 0))));
    for fam in [Family::Dpmac, Family::Dpmcp, Family::Dpbp, Family::Dpcon] {
        v.objs.insert(r(fam, 3), boot_obj(Some(root())));
    }
    v
}

/// The 4-row converge run of `tests/journal_lift.rs`: create dpni, create dpbp, connect to
/// dpmac.3, bind.
fn converge_run() -> (RunJournal, u32) {
    let journal: JournalHandle = Rc::new(RefCell::new(RunJournal::new()));
    let backend = Recording::new(FakeBackend::new(), Rc::clone(&journal))
        .with_root(FakeBackend::DEFAULT_ROOT);
    let lbl = ConstructName::from("port");
    let dpni = backend.create_dpni(&lbl, &DpniCfg::defaults()).unwrap();
    backend.dpbp_create(None, &lbl).unwrap();
    backend.connect(dpni, DpmacId::new(3)).unwrap();
    backend.bind(dpni).unwrap();
    let journal = journal.borrow().clone();
    (journal, dpni.into_inner())
}

#[test]
fn an_admitted_run_reports_admission_per_step() {
    let (journal, dpni) = converge_run();
    let steps = lift(&journal).expect("every entry of the run lifts");
    let adm = check(&boot(), &journal, &steps).expect("the converged run admits");

    assert_eq!(adm.steps.len(), 4, "one verdict per step");
    let unknowns: Vec<_> = adm.steps.iter().map(|s| s.unknowns.clone()).collect();
    let create = vec![
        UnknownConjunct::ContainerPerms,
        UnknownConjunct::ContainerLock,
    ];
    assert_eq!(
        unknowns,
        vec![
            create.clone(),
            create,
            vec![],
            vec![
                UnknownConjunct::Plugged,
                UnknownConjunct::BusVisible,
                UnknownConjunct::Draw(Family::Dpmcp),
                UnknownConjunct::Draw(Family::Dpbp),
                UnknownConjunct::Draw(Family::Dpcon),
            ],
        ],
        "each step names exactly the conjuncts the journal under-determines",
    );

    let dpni = r(Family::Dpni, dpni);
    assert_eq!(adm.post.objs[&dpni].bind, BindView::Kernel);
    assert_eq!(
        adm.post.peer_of(dpni),
        Some(EndpointRef {
            obj: r(Family::Dpmac, 3),
            port: 0
        })
    );
}

#[test]
fn the_verdict_is_re_derived_not_replayed_structurally() {
    let (journal, _) = converge_run();
    let steps = lift(&journal).unwrap();
    let mut init = boot();
    let other = r(Family::Dpni, 99);
    init.objs
        .insert(other, init.objs[&r(Family::Dpmcp, 3)].clone());
    let mac = EndpointRef {
        obj: r(Family::Dpmac, 3),
        port: 0,
    };
    init.edges.insert((
        mac,
        EndpointRef {
            obj: other,
            port: 0,
        },
    ));

    let refusal = check(&init, &journal, &steps).expect_err("the occupied dpmac flips step 2");
    assert_eq!(refusal.index, 2);
    assert_eq!(refusal.action, steps[2].action);
    assert_eq!(refusal.reason, RefusalReason::EndpointOccupied(mac));
    assert_eq!(refusal.admitted.len(), 2, "the admitted prefix survives");
}
