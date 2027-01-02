//! Journal→action lift over a recorded fake-MC run (trace-conformance spec "A converge run
//! becomes a model trace"; ADR-0025 §1/§2): the run drives the `Recording` layer over the
//! testkit `FakeBackend`, and its journal lifts one-for-one to lifecycle actions whose verbs
//! resolve to accepted policy rows.

use std::cell::RefCell;
use std::rc::Rc;

use dpaa2_api::contract::fake::FakeBackend;
use dpaa2_api::contract::{JournalHandle, KernelControl, McControl, Recording};
use dpaa2_api::core::family::Family;
use dpaa2_api::core::model::DpmacId;
use dpaa2_api::core::types::ConstructName;
use dpaa2_api::families::dpni::DpniCfg;
use dpaa2_api::plan::rollback::RunJournal;
use dpaa2_verify::board::adapter::{EndpointRef, ModelAction, ObjRef, ROOT_CONTAINER};
use dpaa2_verify::intent::lift::lift;

#[test]
fn a_converge_run_becomes_a_model_trace() {
    let journal: JournalHandle = Rc::new(RefCell::new(RunJournal::new()));
    let backend = Recording::new(FakeBackend::new(), Rc::clone(&journal))
        .with_root(FakeBackend::DEFAULT_ROOT);
    let lbl = ConstructName::from("port");
    let dpni = backend.create_dpni(&lbl, &DpniCfg::defaults()).unwrap();
    backend.dpbp_create(None, &lbl).unwrap();
    backend.connect(dpni, DpmacId::new(3)).unwrap();
    backend.bind(dpni).unwrap();
    let journal = journal.borrow().clone();
    assert_eq!(journal.len(), 4, "every mutating verb journaled one row");

    let root = ObjRef {
        fam: Family::Dprc,
        num: ROOT_CONTAINER.into_inner(),
    };
    let dpni_ref = ObjRef {
        fam: Family::Dpni,
        num: dpni.into_inner(),
    };
    let steps = lift(&journal).expect("every entry of the run lifts");
    let actions: Vec<_> = steps.iter().map(|s| s.action.clone()).collect();
    assert_eq!(
        actions,
        vec![
            ModelAction::CreateObject {
                fam: Family::Dpni,
                container: root,
            },
            ModelAction::CreateObject {
                fam: Family::Dpbp,
                container: root,
            },
            ModelAction::ConnectEdge {
                a: EndpointRef {
                    obj: dpni_ref,
                    port: 0,
                },
                b: EndpointRef {
                    obj: ObjRef {
                        fam: Family::Dpmac,
                        num: 3,
                    },
                    port: 0,
                },
            },
            ModelAction::KernelBind { obj: dpni_ref },
        ],
        "the lifted actions and operands match the run's actuations in order",
    );

    let verbs: Vec<Vec<&str>> = steps
        .iter()
        .map(|s| s.verbs.iter().map(|(k, _)| k.as_str()).collect())
        .collect();
    assert_eq!(
        verbs,
        vec![
            vec!["dpni create"],
            vec!["dpbp create"],
            vec!["dprc connect"],
            vec![],
        ]
    );
    for (key, verdict) in steps.iter().flat_map(|s| &s.verbs) {
        assert!(
            verdict.starts_with("accepted"),
            "{key} resolved to {verdict}"
        );
    }
}
