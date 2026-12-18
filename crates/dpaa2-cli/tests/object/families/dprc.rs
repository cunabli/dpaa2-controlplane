//! `object dprc list` and `object dprc show` on a fake board with two child containers
//! (nested-cli task 5.1).

use std::collections::BTreeMap;

use dpaa2_api::contract::fake::FakeBackend;
use dpaa2_api::core::family::Family;
use dpaa2_api::core::model::{DprcId, ObjectRef};
use dpaa2_api::families::dprc::{ContainerState, Options};
use dpaa2_api::families::pool_lifecycle::{ObservedPoolObject, RawLabel};
use dpaa2_api::intent::compiled::Container;
use dpaa2_api::plan::dprc::ObservedContainer;
use dpaa2_cli::error::exit::Exit;

use crate::common::{BoardOf, FakeBoard, run_on};

/// Asserts a snapshot kept beside the other `object` snapshots, named by its command path.
macro_rules! snapshot {
    ($name:expr, $value:expr) => {
        insta::with_settings!({ snapshot_path => "../snapshots" }, {
            insta::assert_snapshot!($name, $value);
        })
    };
}

fn row(family: Family, id: u32, label: &str, plugged: bool) -> ObservedPoolObject {
    ObservedPoolObject {
        object: ObjectRef::new(family, id),
        label: RawLabel::from(label),
        plugged,
        drawn: false,
    }
}

/// A root holding two child containers, one labelled, and a dpni and a dpbp; the labelled child
/// holds a labelled dpni and an unlabelled dpio.
fn board() -> FakeBackend {
    let root = DprcId::ROOT;
    let child = DprcId::new(2);
    let mut board = FakeBackend::new();
    for listed in [
        row(Family::Dprc, 2, "neta", true),
        row(Family::Dpni, 0, "", true),
        row(Family::Dprc, 3, "", true),
        row(Family::Dpbp, 1, "", false),
    ] {
        board = board.with_pool_object(root, listed);
    }
    for listed in [
        row(Family::Dpni, 4, "lan0", true),
        row(Family::Dpio, 9, "", true),
    ] {
        board = board.with_pool_object(child, listed);
    }
    let options = Options {
        spawn: false,
        alloc: true,
        obj_create: true,
        topology_changes: false,
    };
    board.with_container(
        child,
        ObservedContainer {
            state: ContainerState::Populated,
            options,
            label: "neta".into(),
            placement: Container::Root,
            residents: BTreeMap::new(),
        },
    )
}

/// Runs `object dprc` with `arguments` on the board, in `format`.
fn dprc(format: &str, arguments: &[&str]) -> (Exit, String, String) {
    let mut command = vec!["dpaa2ctl", "--format", format, "object", "dprc"];
    command.extend_from_slice(arguments);
    run_on(&command, BoardOf(board))
}

#[test]
fn list_shows_each_container_the_root_holds() {
    let (code, stdout, stderr) = dprc("table", &["list"]);
    assert_eq!((code, stderr.as_str()), (Exit::Done, ""));
    assert_eq!(
        stdout,
        "OBJECT  LABEL  PLUGGED\ndprc.2  neta   yes\ndprc.3  -      yes\n"
    );
    snapshot!("list__table", stdout);
    let (code, stdout, _) = dprc("json", &["list"]);
    assert_eq!(code, Exit::Done);
    let document: serde_json::Value = serde_json::from_str(&stdout).unwrap();
    assert_eq!(document["kind"], "object_list");
    assert_eq!(
        document["items"][1],
        serde_json::json!({"family": "dprc", "id": "dprc.3", "label": null, "plugged": true})
    );
    snapshot!("list__json", stdout);
}

#[test]
fn list_of_a_family_with_no_object_is_the_header_alone() {
    let (code, stdout, stderr) = run_on(&["dpaa2ctl", "object", "dprc", "list"], FakeBoard);
    assert_eq!((code, stderr.as_str()), (Exit::Done, ""));
    assert_eq!(stdout, "OBJECT  LABEL  PLUGGED\n");
    snapshot!("list__empty_table", stdout);
    let arguments = ["dpaa2ctl", "--format", "json", "object", "dprc", "list"];
    let (code, stdout, _) = run_on(&arguments, FakeBoard);
    assert_eq!(code, Exit::Done);
    let document: serde_json::Value = serde_json::from_str(&stdout).unwrap();
    assert_eq!(document["items"], serde_json::json!([]));
    snapshot!("list__empty_json", stdout);
}

#[test]
fn list_reads_the_container_given() {
    // The child holds no container, so its dprc list is empty.
    let (code, stdout, _) = dprc("table", &["list", "--container", "dprc.2"]);
    assert_eq!(code, Exit::Done);
    assert_eq!(stdout, "OBJECT  LABEL  PLUGGED\n");
    snapshot!("list__container_table", stdout);
    let (code, stdout, _) = dprc("json", &["list", "--container=dprc.2"]);
    assert_eq!(code, Exit::Done);
    snapshot!("list__container_json", stdout);
}

#[test]
fn show_of_a_child_reads_its_label_state_options_and_objects() {
    let (code, stdout, stderr) = dprc("table", &["show", "dprc.2"]);
    assert_eq!((code, stderr.as_str()), (Exit::Done, ""));
    assert_eq!(
        stdout,
        "id: dprc.2\nlabel: neta\nstate: populated\noptions:\n  spawn: no\n  alloc: yes\n  \
         obj_create: yes\n  topology_changes: no\nobjects: 2\n  OBJECT  LABEL  PLUGGED\n  \
         dpni.4  lan0   yes\n  dpio.9  -      yes\n"
    );
    snapshot!("show__table", stdout);
    let (code, stdout, _) = dprc("json", &["show", "dprc.2"]);
    assert_eq!(code, Exit::Done);
    let document: serde_json::Value = serde_json::from_str(&stdout).unwrap();
    assert_eq!(document["kind"], "dprc");
    assert_eq!(document["id"], "dprc.2");
    assert_eq!(document["options"]["alloc"], true);
    assert_eq!(document["objects"][1]["label"], serde_json::Value::Null);
    snapshot!("show__json", stdout);
}

#[test]
fn show_of_the_root_reads_only_its_objects() {
    let (code, stdout, _) = dprc("table", &["show", "dprc.1"]);
    assert_eq!(code, Exit::Done);
    assert!(
        stdout.starts_with(
            "id: dprc.1\nlabel: unknown\nstate: unknown\noptions:\n  spawn: unknown\n"
        ),
        "{stdout}"
    );
    assert!(stdout.contains("objects: 4\n"), "{stdout}");
    snapshot!("show__root_table", stdout);
    let (code, stdout, _) = dprc("json", &["show", "dprc.1"]);
    assert_eq!(code, Exit::Done);
    let document: serde_json::Value = serde_json::from_str(&stdout).unwrap();
    assert_eq!(document["state"], serde_json::Value::Null);
    assert_eq!(document["options"]["spawn"], serde_json::Value::Null);
    snapshot!("show__root_json", stdout);
}

#[test]
fn show_of_an_absent_container_is_a_coded_refusal() {
    let (code, stdout, stderr) = dprc("table", &["show", "dprc.7"]);
    assert_eq!((code, stdout.as_str()), (Exit::Refused, ""));
    assert_eq!(
        stderr,
        "error[E0415]: object-not-found: dprc.7 is not held by dprc.1\n  object: dprc.7\n"
    );
    snapshot!("show__absent_table", stderr);
    let (code, stdout, stderr) = dprc("json", &["show", "dprc.7"]);
    assert_eq!((code, stderr.as_str()), (Exit::Refused, ""));
    let document: serde_json::Value = serde_json::from_str(&stdout).unwrap();
    assert_eq!(document["errors"][0]["name"], "object-not-found");
    snapshot!("show__absent_json", stdout);
}
