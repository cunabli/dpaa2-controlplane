//! `object dprc list` and `object dprc show` on a fake board with two child containers
//! (nested-cli task 5.1), and the verbs that change containers on a board the test keeps
//! (object-mutations task 1.2), each act checked by a read after it (object-mutations task
//! 1.1.4).

use std::collections::BTreeMap;

use dpaa2_api::contract::fake::FakeBackend;
use dpaa2_api::contract::{DpseciDetail, DpseciPortalReadout, KernelControl, McControl};
use dpaa2_api::core::error::Error;
use dpaa2_api::core::family::Family;
use dpaa2_api::core::model::{DpniId, DprcId, ObjectRef, ObservedDpni};
use dpaa2_api::families::dprc::{ContainerState, Options};
use dpaa2_api::families::dpseci::OptionMask;
use dpaa2_api::families::pool_lifecycle::{ObservedPoolObject, RawDriver, RawLabel};
use dpaa2_api::intent::compiled::Container;
use dpaa2_api::plan::dprc::ObservedContainer;
use dpaa2_cli::error::exit::Exit;

use crate::common::board::Kept;
use crate::common::{BoardOf, FakeBoard, NoBoard, run_on};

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
    let root = FakeBackend::DEFAULT_ROOT;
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
        "id: dprc.2\nlabel: neta\nstate: populated\nlocked: unknown\ndriver: -\n\
         driver_override: -\noptions:\n  spawn: no\n  alloc: yes\n  \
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
            "id: dprc.1\nlabel: unknown\nstate: unknown\nlocked: unknown\ndriver: unknown\n\
             driver_override: unknown\noptions:\n  spawn: unknown\n"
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

/// The board the verbs act on: the board above, with dpni.3 in the root and the unplugged
/// dpbp.5 in dprc.2.
fn acting() -> FakeBackend {
    board()
        .with_dpni(ObservedDpni {
            id: DpniId::new(3),
            label: None,
            connected_to: None,
            mac: None,
            netdev: None,
            attributes: BTreeMap::new(),
            cfg_observation: None,
        })
        .with_pool_object(FakeBackend::DEFAULT_ROOT, row(Family::Dpni, 3, "", true))
        .with_pool_object(DprcId::new(2), row(Family::Dpbp, 5, "", false))
}

/// A firmware refusal.
fn refusal() -> Error {
    Error::McStatus { status: 0x6 }
}

/// Runs `object dprc` with `arguments`, in `format`, on a fresh board `fresh` builds and the
/// test keeps: the exit, stdout, stderr and the board as the run left it.
fn act(
    fresh: fn() -> FakeBackend,
    format: &str,
    arguments: &[&str],
) -> (Exit, String, String, Kept) {
    act_on(fresh, FakeBackend::DEFAULT_ROOT, format, arguments)
}

/// [`act`] on a board opened at `root`.
fn act_on(
    fresh: fn() -> FakeBackend,
    root: DprcId,
    format: &str,
    arguments: &[&str],
) -> (Exit, String, String, Kept) {
    let board = Kept::on(fresh(), root);
    let mut command = vec!["dpaa2ctl", "--format", format, "object", "dprc"];
    command.extend_from_slice(arguments);
    let (code, stdout, stderr) = run_on(&command, board.clone());
    (code, stdout, stderr, board)
}

/// Runs a verb that must be refused as a usage error before any board is asked for.
fn usage_error(arguments: &[&str]) -> String {
    let mut command = vec!["dpaa2ctl", "object", "dprc"];
    command.extend_from_slice(arguments);
    let (code, stdout, stderr) = run_on(&command, NoBoard);
    assert_eq!((code, stdout.as_str()), (Exit::Usage, ""), "{stderr}");
    stderr
}

/// The JSON document of `text`.
fn document(text: &str) -> serde_json::Value {
    serde_json::from_str(text).unwrap()
}

/// Each call the board audited whose name starts with one of `prefixes`.
fn sent(board: &Kept, prefixes: &[&str]) -> Vec<String> {
    board
        .0
        .audit()
        .into_iter()
        .filter(|entry| prefixes.iter().any(|prefix| entry.starts_with(prefix)))
        .collect()
}

#[test]
fn a_create_with_only_its_label_reads_back_the_default_options() {
    let (code, stdout, stderr, _) = act(FakeBackend::new, "json", &["create", "--label", "netb"]);
    assert_eq!((code, stderr.as_str()), (Exit::Done, ""));
    let created = document(&stdout);
    assert_eq!(created["kind"], "dprc");
    assert_eq!(created["id"], "dprc.2");
    assert_eq!(created["label"], "netb");
    assert_eq!(
        created["options"],
        serde_json::json!({"spawn": true, "alloc": true, "obj_create": true, "topology_changes": false})
    );
    snapshot!("create__json", stdout);
    let (code, stdout, _, _) = act(FakeBackend::new, "table", &["create", "--label", "netb"]);
    assert_eq!(code, Exit::Done);
    snapshot!("create__table", stdout);
}

#[test]
fn a_create_without_its_label_is_a_usage_error() {
    let stderr = usage_error(&["create"]);
    assert!(stderr.contains("--label"), "{stderr}");
}

// The run reads no input: it asks nothing, so a closed standard input changes nothing.
#[test]
fn a_destroy_runs_without_confirmation_and_unlists_the_container() {
    let (code, stdout, stderr, _) = act(acting, "json", &["destroy", "dprc.3"]);
    assert_eq!((code, stderr.as_str()), (Exit::Done, ""));
    let destroyed = document(&stdout);
    assert_eq!(destroyed["kind"], "object_presence");
    assert_eq!(destroyed["listed"], false);
    snapshot!("destroy__json", stdout);
    let (code, stdout, _, _) = act(acting, "table", &["destroy", "dprc.3"]);
    assert_eq!(code, Exit::Done);
    snapshot!("destroy__table", stdout);
}

#[test]
fn an_assign_moves_an_object_into_the_container_named() {
    let (code, stdout, stderr, _) = act(acting, "json", &["assign", "dpbp.1", "--to", "dprc.2"]);
    assert_eq!((code, stderr.as_str()), (Exit::Done, ""));
    let moved = document(&stdout);
    assert_eq!(moved["kind"], "dpbp");
    assert_eq!(moved["container"], "dprc.2");
    snapshot!("assign__json", stdout);
    let (code, stdout, _, _) = act(acting, "table", &["assign", "dpbp.1", "--to", "dprc.2"]);
    assert_eq!(code, Exit::Done);
    snapshot!("assign__table", stdout);
}

#[test]
fn an_assign_plugs_an_object_where_it_stands() {
    let arguments = ["assign", "dpbp.5", "--plugged", "true"];
    let (code, stdout, stderr, _) = act(acting, "json", &arguments);
    assert_eq!((code, stderr.as_str()), (Exit::Done, ""));
    let plugged = document(&stdout);
    assert_eq!(plugged["container"], "dprc.2");
    assert_eq!(plugged["plugged"], true);
    snapshot!("assign__plugged_json", stdout);
    let (code, stdout, _, _) = act(acting, "table", &arguments);
    assert_eq!(code, Exit::Done);
    snapshot!("assign__plugged_table", stdout);
}

#[test]
fn an_assign_answers_with_the_report_of_the_family_it_moved() {
    let arguments = ["assign", "dpni.3", "--to", "dprc.2"];
    let (code, stdout, stderr, _) = act(acting, "json", &arguments);
    assert_eq!((code, stderr.as_str()), (Exit::Done, ""));
    let moved = document(&stdout);
    assert_eq!(moved["kind"], "dpni");
    assert_eq!(moved["container"], "dprc.2");
    snapshot!("assign__dpni_json", stdout);
    let (code, stdout, _, _) = act(acting, "table", &arguments);
    assert_eq!(code, Exit::Done);
    snapshot!("assign__dpni_table", stdout);
}

#[test]
fn an_assign_takes_its_container_by_option_and_something_to_do() {
    usage_error(&["assign", "dpni.3", "dprc.2"]);
    let stderr = usage_error(&["assign", "dpni.3"]);
    assert!(
        stderr.contains("--to") && stderr.contains("--plugged"),
        "{stderr}"
    );
}

#[test]
fn an_unassign_returns_the_object_to_the_root() {
    let arguments = ["unassign", "dpio.9", "--from", "dprc.2"];
    let (code, stdout, stderr, _) = act(acting, "json", &arguments);
    assert_eq!((code, stderr.as_str()), (Exit::Done, ""));
    assert_eq!(document(&stdout)["container"], "dprc.1");
    snapshot!("unassign__json", stdout);
    let (code, stdout, _, _) = act(acting, "table", &arguments);
    assert_eq!(code, Exit::Done);
    snapshot!("unassign__table", stdout);
    let stderr = usage_error(&["unassign", "dpio.9"]);
    assert!(stderr.contains("--from"), "{stderr}");
}

#[test]
fn a_config_sets_the_label_the_lock_or_both() {
    for (name, arguments, label) in [
        (
            "config__",
            &["config", "dprc.2", "--label", "netb"][..],
            "netb",
        ),
        (
            "config__locked_",
            &["config", "dprc.2", "--locked", "true"],
            "neta",
        ),
        (
            "config__both_",
            &["config", "dprc.2", "--label", "netb", "--locked", "true"],
            "netb",
        ),
    ] {
        let (code, stdout, stderr, board) = act(acting, "json", arguments);
        assert_eq!((code, stderr.as_str()), (Exit::Done, ""), "{name}");
        let configured = document(&stdout);
        assert_eq!(configured["label"], label, "{name}");
        // No backend reads the lock back.
        assert_eq!(configured["locked"], serde_json::Value::Null, "{name}");
        snapshot!(format!("{name}json"), stdout);
        let (code, stdout, _, _) = act(acting, "table", arguments);
        assert_eq!(code, Exit::Done, "{name}");
        snapshot!(format!("{name}table"), stdout);
        let locks = sent(&board, &["dprc_set_locked"]);
        assert_eq!(
            locks.len(),
            usize::from(arguments.contains(&"--locked")),
            "{name}"
        );
    }
    usage_error(&["config", "dprc.2"]);
}

#[test]
fn a_bind_reads_back_the_driver_from_the_kernel() {
    let (code, stdout, stderr, _) = act(acting, "json", &["bind", "dprc.2", "--driver", "vfio"]);
    assert_eq!((code, stderr.as_str()), (Exit::Done, ""));
    let bound = document(&stdout);
    assert_eq!(bound["driver"], "vfio-fsl-mc");
    assert_eq!(bound["driver_override"], "vfio-fsl-mc");
    snapshot!("bind__json", stdout);
    let (code, stdout, _, _) = act(acting, "table", &["bind", "dprc.2", "--driver", "vfio"]);
    assert_eq!(code, Exit::Done);
    snapshot!("bind__table", stdout);
    let arguments = ["bind", "dprc.2", "--driver", "kernel"];
    let (code, stdout, stderr, _) = act(acting, "json", &arguments);
    assert_eq!((code, stderr.as_str()), (Exit::Done, ""));
    assert_eq!(document(&stdout)["driver"], "fsl_mc_dprc");
    snapshot!("bind__kernel_json", stdout);
    let (code, stdout, _, _) = act(acting, "table", &arguments);
    assert_eq!(code, Exit::Done);
    snapshot!("bind__kernel_table", stdout);
    let stderr = usage_error(&["bind", "dprc.2"]);
    assert!(stderr.contains("--driver"), "{stderr}");
}

/// The acting board, whose VFIO bind is refused once its override is set.
fn bind_refused() -> FakeBackend {
    acting().with_vfio_bind_refusal(refusal)
}

/// The acting board, whose VFIO override is refused.
fn override_refused() -> FakeBackend {
    acting().with_vfio_override_refusal(refusal)
}

#[test]
fn a_part_done_bind_is_reported_with_the_override_it_set() {
    let arguments = ["bind", "dprc.2", "--driver", "vfio"];
    let (code, stdout, stderr, _) = act(bind_refused, "json", &arguments);
    assert_eq!((code, stderr.as_str()), (Exit::Failed, ""));
    let failed = document(&stdout);
    assert_eq!(failed["standing"]["driver_override"], "vfio-fsl-mc");
    assert_eq!(failed["standing"]["driver"], serde_json::Value::Null);
    assert_eq!(failed["errors"][0]["act"]["action"], "bind", "{failed}");
    assert_eq!(
        failed["errors"][0]["act"]["object"]["id"], "dprc.2",
        "{failed}"
    );
    snapshot!("bind__part_done_json", stdout);
    let (code, stdout, stderr, _) = act(bind_refused, "table", &arguments);
    assert_eq!((code, stdout.as_str()), (Exit::Failed, ""));
    snapshot!("bind__part_done_table", stderr);
}

#[test]
fn a_refused_override_leaves_the_container_as_it_was() {
    let arguments = ["bind", "dprc.2", "--driver", "vfio"];
    let (code, stdout, stderr, board) = act(override_refused, "json", &arguments);
    assert_eq!((code, stderr.as_str()), (Exit::Refused, ""));
    assert_eq!(
        document(&stdout)["standing"]["driver_override"],
        serde_json::Value::Null
    );
    assert_eq!(sent(&board, &["vfio_bind"]), Vec::<String>::new());
    // The override is the first call of a VFIO bind, and the library names it a bind.
    assert_eq!(document(&stdout)["errors"][0]["act"]["action"], "bind");
    snapshot!("bind__override_refused_json", stdout);
    let (code, stdout, stderr, _) = act(override_refused, "table", &arguments);
    assert_eq!((code, stdout.as_str()), (Exit::Refused, ""));
    snapshot!("bind__override_refused_table", stderr);
}

/// The acting board, its dprc.2 bound to VFIO.
fn vfio_bound() -> FakeBackend {
    let board = acting();
    board.vfio_set_override(DprcId::new(2)).unwrap();
    board.vfio_bind(DprcId::new(2)).unwrap();
    board
}

/// The acting board, its dprc.2 bound to the kernel's container driver.
fn kernel_bound() -> FakeBackend {
    let board = acting();
    board.dprc_kernel_bind(DprcId::new(2)).unwrap();
    board
}

#[test]
fn an_unbind_takes_the_container_from_its_driver() {
    // The kernel's generic release leaves the override the kernel bind wrote.
    for (name, fresh, call, left) in [
        (
            "unbind__",
            vfio_bound as fn() -> FakeBackend,
            "vfio_unbind",
            None,
        ),
        (
            "unbind__kernel_",
            kernel_bound,
            "unbind_current",
            Some("fsl_mc_dprc"),
        ),
    ] {
        let (code, stdout, stderr, board) = act(fresh, "json", &["unbind", "dprc.2"]);
        assert_eq!((code, stderr.as_str()), (Exit::Done, ""), "{name}");
        let unbound = document(&stdout);
        assert_eq!(unbound["driver"], serde_json::Value::Null, "{name}");
        assert_eq!(
            unbound["driver_override"],
            serde_json::json!(left),
            "{name}"
        );
        assert_eq!(sent(&board, &[call]), [format!("{call}:dprc.2")], "{name}");
        snapshot!(format!("{name}json"), stdout);
        let (code, stdout, _, _) = act(fresh, "table", &["unbind", "dprc.2"]);
        assert_eq!(code, Exit::Done, "{name}");
        snapshot!(format!("{name}table"), stdout);
    }
}

#[test]
fn a_verb_on_an_absent_container_is_refused_before_any_act() {
    let arguments = ["config", "dprc.7", "--label", "netb"];
    let (code, stdout, stderr, board) = act(acting, "json", &arguments);
    assert_eq!((code, stderr.as_str()), (Exit::Refused, ""));
    assert_eq!(document(&stdout)["errors"][0]["code"], "E0415");
    assert_eq!(sent(&board, &["dprc_set"]), Vec::<String>::new());
    snapshot!("config__absent_json", stdout);
    let (code, stdout, stderr, _) = act(acting, "table", &arguments);
    assert_eq!((code, stdout.as_str()), (Exit::Refused, ""));
    snapshot!("config__absent_table", stderr);
}

/// The acting board, whose assign does not take.
fn assign_not_taken() -> FakeBackend {
    acting().with_assign_that_does_not_take()
}

/// The acting board, whose unassign does not take.
fn unassign_not_taken() -> FakeBackend {
    acting().with_unassign_that_does_not_take()
}

/// The acting board, whose container label set does not take.
fn label_not_taken() -> FakeBackend {
    acting().with_container_label_set_that_does_not_take()
}

/// The acting board, whose container bind does not bind.
fn bind_not_taken() -> FakeBackend {
    acting().with_container_bind_that_does_not_bind()
}

/// The acting board, whose VFIO override does not take.
fn override_not_taken() -> FakeBackend {
    acting().with_driver_override_that_does_not_take()
}

/// The acting board, its dprc.2 bound to the kernel, whose unbind leaves the driver.
fn unbind_not_taken() -> FakeBackend {
    kernel_bound().with_container_unbind_that_leaves_the_driver()
}

#[test]
fn an_act_the_board_does_not_show_is_refused_with_the_object_as_it_stands() {
    for (name, fresh, arguments, code, action) in [
        (
            "assign__not_taken_",
            assign_not_taken as fn() -> FakeBackend,
            &["assign", "dpbp.1", "--to", "dprc.2"][..],
            "E0422",
            "assign",
        ),
        (
            "unassign__not_taken_",
            unassign_not_taken,
            &["unassign", "dpio.9", "--from", "dprc.2"],
            "E0422",
            "unassign",
        ),
        (
            "config__label_not_set_",
            label_not_taken,
            &["config", "dprc.2", "--label", "netb"],
            "E0421",
            "config",
        ),
        (
            "bind__override_not_set_",
            override_not_taken,
            &["bind", "dprc.2", "--driver", "vfio"],
            "E0426",
            "bind",
        ),
        (
            "unbind__still_bound_",
            unbind_not_taken,
            &["unbind", "dprc.2"],
            "E0419",
            "unbind",
        ),
    ] {
        let (exit, stdout, stderr, board) = act(fresh, "json", arguments);
        assert_eq!((exit, stderr.as_str()), (Exit::Refused, ""), "{name}");
        let refused = document(&stdout);
        assert_eq!(refused["errors"][0]["code"], code, "{name}");
        assert_eq!(refused["errors"][0]["act"]["action"], action, "{name}");
        // An override that did not take sends no bind.
        assert_eq!(sent(&board, &["vfio_bind"]), Vec::<String>::new(), "{name}");
        snapshot!(format!("{name}json"), stdout);
        let (exit, stdout, stderr, _) = act(fresh, "table", arguments);
        assert_eq!((exit, stdout.as_str()), (Exit::Refused, ""), "{name}");
        snapshot!(format!("{name}table"), stderr);
    }
}

// A bind writes the driver override before it binds, so a bind that does not take leaves
// the override changed: the board changed, and the exit says so.
#[test]
fn a_bind_that_does_not_bind_is_reported_with_the_override_it_wrote() {
    for (name, driver, written) in [
        ("bind__kernel_not_set_", "kernel", "fsl_mc_dprc"),
        ("bind__vfio_not_set_", "vfio", "vfio-fsl-mc"),
    ] {
        let arguments = ["bind", "dprc.2", "--driver", driver];
        let (exit, stdout, stderr, _) = act(bind_not_taken, "json", &arguments);
        assert_eq!((exit, stderr.as_str()), (Exit::Failed, ""), "{name}");
        let failed = document(&stdout);
        assert_eq!(failed["errors"][0]["code"], "E0425", "{name}");
        assert_eq!(failed["errors"][0]["act"]["action"], "bind", "{name}");
        assert_eq!(failed["standing"]["driver_override"], written, "{name}");
        assert_eq!(
            failed["standing"]["driver"],
            serde_json::Value::Null,
            "{name}"
        );
        snapshot!(format!("{name}json"), stdout);
        let (exit, stdout, stderr, _) = act(bind_not_taken, "table", &arguments);
        assert_eq!((exit, stdout.as_str()), (Exit::Failed, ""), "{name}");
        snapshot!(format!("{name}table"), stderr);
    }
}

#[test]
fn on_another_root_a_create_lists_the_new_container_in_that_root() {
    let root = DprcId::new(5);
    let arguments = ["--root", "dprc.5", "create", "--label", "netb"];
    let (code, stdout, stderr, kept) = act_on(
        || FakeBackend::new().with_root(DprcId::new(5)),
        root,
        "json",
        &arguments,
    );
    assert_eq!((code, stderr.as_str()), (Exit::Done, ""));
    let created = document(&stdout);
    assert_eq!(created["id"], "dprc.6");
    let listed = kept.0.observe_objects(Some(root)).unwrap();
    assert!(
        listed
            .iter()
            .any(|row| row.object == ObjectRef::new(Family::Dprc, 6))
    );
}

/// The acting board, with the kernel's driver holding dpseci.0 in the root beside the
/// unplugged dpseci.1, read with one queue.
fn driver_holds_one() -> FakeBackend {
    let detail = DpseciDetail {
        num_tx_queues: Some(1),
        num_rx_queues: Some(1),
        tx_priorities: vec![1],
        portal: DpseciPortalReadout::Observed {
            options: OptionMask::empty(),
            api_major: 5,
            api_minor: 3,
        },
    };
    acting()
        .with_pool_object(FakeBackend::DEFAULT_ROOT, row(Family::Dpseci, 0, "", true))
        .with_pool_object(FakeBackend::DEFAULT_ROOT, row(Family::Dpseci, 1, "", false))
        .with_bound_object(
            ObjectRef::new(Family::Dpseci, 0),
            RawDriver::from("dpaa2_caam"),
        )
        .with_dpseci_detail(ObjectRef::new(Family::Dpseci, 1), detail)
}

// The driver takes no crypto interface after boot, so a plug where it serves is refused.
#[test]
fn an_assign_plugging_a_crypto_interface_where_a_driver_holds_one_is_refused() {
    let arguments = ["assign", "dpseci.1", "--plugged", "true"];
    let (code, stdout, stderr, board) = act(driver_holds_one, "json", &arguments);
    assert_eq!((code, stderr.as_str()), (Exit::Refused, ""));
    let refused = document(&stdout);
    assert_eq!(refused["errors"][0]["code"], "E0430");
    assert_eq!(refused["errors"][0]["act"]["action"], "assign");
    assert_eq!(
        board.0.observe_objects(None).unwrap(),
        driver_holds_one().observe_objects(None).unwrap()
    );
    assert_eq!(board.0.audit(), Vec::<String>::new());
    snapshot!("assign__driver_holds_one_json", stdout);
    let (code, stdout, stderr, _) = act(driver_holds_one, "table", &arguments);
    assert_eq!((code, stdout.as_str()), (Exit::Refused, ""));
    snapshot!("assign__driver_holds_one_table", stderr);
}
