//! `mc objects` on a fake board with a child container (nested-cli task 4.1).

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::process::ExitCode;
use std::rc::Rc;

use dpaa2_api::contract::fake::FakeBackend;
use dpaa2_api::core::error::Error;
use dpaa2_api::core::family::Family;
use dpaa2_api::core::model::{DprcId, ObjectRef};
use dpaa2_api::families::dprc::{ContainerState, ObservedResident, Options};
use dpaa2_api::families::pool_lifecycle::{ObservedPoolObject, RawLabel};
use dpaa2_api::intent::compiled::Container;
use dpaa2_api::plan::dprc::ObservedContainer;
use dpaa2_cli::board::{BoardProvider, BoardVisitor, SeatFailure};
use dpaa2_cli::cli::BackendChoice;
use dpaa2_cli::error::exit::Exit;
use dpaa2_mc::{RestoolMc, Runner};
use dpaa2_tools::orchestration::run::Run;
use dpaa2_trace::SharedExporter;

use crate::common::{BoardOf, FakeBoard, RecordingUdev, only_basic_styles, run_on};

fn row(family: Family, id: u32, plugged: bool) -> ObservedPoolObject {
    ObservedPoolObject {
        object: ObjectRef::new(family, id),
        label: RawLabel::from(""),
        plugged,
        drawn: false,
    }
}

fn child(label: &str, options: Options, residents: &[(Family, u32, bool)]) -> ObservedContainer {
    ObservedContainer {
        state: if residents.is_empty() {
            ContainerState::Created
        } else {
            ContainerState::Populated
        },
        options,
        label: label.into(),
        placement: Container::Root,
        residents: residents
            .iter()
            .map(|&(family, id, plugged)| {
                let resident = ObservedResident {
                    origin: None,
                    plugged,
                };
                (ObjectRef::new(family, id), resident)
            })
            .collect::<BTreeMap<_, _>>(),
    }
}

/// A root with neighbouring pool objects, a populated child with one unplugged resident and an
/// empty child that has no option set.
fn board() -> FakeBackend {
    let root = FakeBackend::DEFAULT_ROOT;
    let mut board = FakeBackend::new();
    for id in 0..4 {
        board = board.with_pool_object(root, row(Family::Dpbp, id, true));
    }
    for (family, id, plugged) in [
        (Family::Dprc, 2, true),
        (Family::Dprc, 3, true),
        (Family::Dpni, 0, true),
        (Family::Dpni, 2, true),
        (Family::Dpmac, 3, true),
        (Family::Dpmcp, 7, false),
    ] {
        board = board.with_pool_object(root, row(family, id, plugged));
    }
    let none = Options {
        spawn: false,
        alloc: false,
        obj_create: false,
        topology_changes: false,
    };
    board
        .with_container(
            DprcId::new(2),
            child(
                "router",
                Options::DEFAULT,
                &[
                    (Family::Dpni, 3, true),
                    (Family::Dpni, 4, false),
                    (Family::Dpio, 8, true),
                ],
            ),
        )
        .with_container(DprcId::new(3), child("", none, &[]))
}

#[test]
fn mc_objects_lists_each_container_as_a_block() {
    let (code, stdout, stderr) = run_on(&["dpaa2ctl", "mc", "objects"], BoardOf(board));
    assert_eq!(code, Exit::Done);
    assert_eq!(stderr, "");
    assert!(stdout.contains("    dpbp   4  dpbp.0-3\n"), "{stdout}");
    assert!(
        stdout.contains("3: dprc.3@dprc.1: <> state created objects 0\n"),
        "{stdout}"
    );
    insta::assert_snapshot!("table", stdout);
}

#[test]
fn mc_objects_lists_every_object_in_json() {
    let (code, stdout, stderr) = run_on(
        &["dpaa2ctl", "--format", "json", "mc", "objects"],
        BoardOf(board),
    );
    assert_eq!(code, Exit::Done);
    assert_eq!(stderr, "");
    let document: serde_json::Value = serde_json::from_str(&stdout).unwrap();
    assert_eq!(document["kind"], "objects");
    let containers = document["containers"].as_array().unwrap();
    assert_eq!(containers.len(), 3);
    assert_eq!(containers[0]["root"], true);
    assert_eq!(containers[0]["objects"].as_array().unwrap().len(), 10);
    assert_eq!(containers[1]["holder"], "dprc.1");
    assert_eq!(containers[1]["label"], "router");
    assert_eq!(containers[2]["label"], serde_json::Value::Null);
    insta::assert_snapshot!("json", stdout);
}

#[test]
fn an_empty_board_is_the_root_block_alone() {
    let (code, stdout, _) = run_on(&["dpaa2ctl", "mc", "objects"], FakeBoard);
    assert_eq!(code, Exit::Done);
    assert_eq!(stdout, "1: dprc.1: <ROOT> objects 0\n");
}

#[test]
fn color_bolds_the_identity_and_marks_the_unplugged_line() {
    let (_, stdout, _) = run_on(
        &["dpaa2ctl", "--color", "always", "mc", "objects"],
        BoardOf(board),
    );
    assert!(stdout.contains("\x1b[1mdprc.2@dprc.1\x1b[0m"), "{stdout:?}");
    assert!(
        stdout.contains("\x1b[33munplugged  dpni.4\x1b[0m"),
        "{stdout:?}"
    );
    assert!(only_basic_styles(&stdout), "{stdout:?}");
}

/// A restool runner that answers every `dprc show` with one root listing and keeps each call.
struct CountingRunner(Rc<RefCell<Vec<String>>>);

impl Runner for CountingRunner {
    fn run(&self, args: &[&str]) -> Result<String, Error> {
        self.0.borrow_mut().push(args.join(" "));
        Ok("dprc.1 contains 3 objects:\n\
            object          label           plugged-state\n\
            dpni.0                          plugged\n\
            dpbp.1                          plugged\n\
            dpni.2                          unplugged\n"
            .to_owned())
    }
}

/// Seats the restool backend on a counting runner that shares its calls with the test.
struct CountingBoard(Rc<RefCell<Vec<String>>>);

impl BoardProvider for CountingBoard {
    type Udev = RecordingUdev;

    fn udev(&self) -> RecordingUdev {
        RecordingUdev::default()
    }

    fn seat<V: BoardVisitor>(
        &self,
        root: DprcId,
        _backend: BackendChoice,
        _exporter: Option<SharedExporter>,
        visitor: V,
    ) -> Result<ExitCode, SeatFailure> {
        let mc = RestoolMc::with_runner(CountingRunner(Rc::clone(&self.0)), root);
        visitor
            .visit(Run::new(mc, FakeBackend::new(), root))
            .map_err(SeatFailure::Command)
    }
}

#[test]
fn mc_objects_lists_the_root_once() {
    // One listing for the objects, one container read for the children; no read per family.
    let calls = Rc::new(RefCell::new(Vec::new()));
    let (code, stdout, _) = run_on(
        &["dpaa2ctl", "mc", "objects"],
        CountingBoard(Rc::clone(&calls)),
    );
    assert_eq!(code, Exit::Done);
    assert!(stdout.contains("dpni.0"), "{stdout}");
    assert_eq!(
        calls.take(),
        vec!["dprc show dprc.1".to_owned(), "dprc show dprc.1".to_owned()]
    );
}
