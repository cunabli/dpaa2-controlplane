//! `mc objects` on a fake board with a child container (nested-cli task 4.1).

use std::collections::BTreeMap;

use dpaa2_api::contract::fake::FakeBackend;
use dpaa2_api::core::family::Family;
use dpaa2_api::core::model::{DprcId, ObjectRef};
use dpaa2_api::families::dprc::{ContainerState, ObservedResident, Options};
use dpaa2_api::families::pool_lifecycle::{ObservedPoolObject, RawLabel};
use dpaa2_api::intent::compiled::Container;
use dpaa2_api::plan::dprc::ObservedContainer;
use dpaa2_cli::error::exit::Exit;

use crate::common::{BoardOf, FakeBoard, only_basic_styles, run_on};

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
    let root = DprcId::ROOT;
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
