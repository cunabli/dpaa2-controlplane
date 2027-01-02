//! `object dpni show` on a fake board with a dpni in the root and one in a child container
//! (nested-cli task 5.2), and the verbs that create, destroy, connect and disconnect interfaces
//! on a board the test keeps (object-mutations task 2.1; object-mutations task 2.2), and that
//! set, bind and unbind them (object-mutations task 2.3), each act checked by a read after it
//! (object-mutations task 1.1.4).

use std::collections::BTreeMap;

use dpaa2_api::contract::fake::FakeBackend;
use dpaa2_api::contract::{KernelControl, McControl};
use dpaa2_api::core::error::Error;
use dpaa2_api::core::family::Family;
use dpaa2_api::core::model::{DpmacId, DpniId, DprcId, LinkType, MacAddr, ObjectRef, ObservedDpni};
use dpaa2_api::core::types::ConstructName;
use dpaa2_api::families::dpio::{ChannelMode, DpioCfg, Priorities};
use dpaa2_api::families::dpni::{
    DpniCfg, DpniObservation, DpniOpt, FsEntries, MacFilterEntries, NumCeetmCh, NumCgs, NumOpr,
    NumQueues, NumTcs, OptionMask, QosEntries, VlanFilterEntries,
};
use dpaa2_api::families::dprc::{ContainerState, Options};
use dpaa2_api::families::pool_lifecycle::{ObservedPoolObject, RawLabel};
use dpaa2_api::intent::compiled::Container;
use dpaa2_api::plan::dprc::ObservedContainer;
use dpaa2_cli::error::exit::Exit;

use crate::common::board::Kept;
use crate::common::{BoardOf, NoBoard, run_on};

/// Asserts a snapshot kept beside the other `object` snapshots, named by its command path.
macro_rules! snapshot {
    ($name:expr, $value:expr) => {
        insta::with_settings!({ snapshot_path => "../snapshots" }, {
            insta::assert_snapshot!($name, $value);
        })
    };
}

/// The MAC the board reports of dpni.3.
const MAC: MacAddr = MacAddr::new([2, 0, 0, 0, 0, 3]);

fn row(id: u32, label: &str) -> ObservedPoolObject {
    ObservedPoolObject {
        object: ObjectRef::new(Family::Dpni, id),
        label: RawLabel::from(label),
        plugged: true,
        drawn: false,
    }
}

/// A root holding dpni.3, labelled wan0 and connected to the PHY dpmac.7; the child dprc.2
/// holds dpni.4, labelled lan0 and unconnected.
fn board() -> FakeBackend {
    let observation = DpniObservation {
        options: OptionMask::empty()
            .with_flag(DpniOpt::SingleSender)
            .with_flag(DpniOpt::CustomCg),
        num_queues: NumQueues::new(8).unwrap(),
        num_tcs: NumTcs::new(1).unwrap(),
        mac_filter_entries: MacFilterEntries::new(16).unwrap(),
        vlan_filter_entries: VlanFilterEntries::new(0).unwrap(),
        qos_entries: QosEntries::new(0).unwrap(),
        fs_entries: FsEntries::new(64).unwrap(),
        num_cgs: NumCgs::new(1).unwrap(),
        num_ceetm_ch: NumCeetmCh::new(1).unwrap(),
        num_opr: NumOpr::new(0).unwrap(),
    };
    let child = DprcId::new(2);
    FakeBackend::new()
        .with_dpmac(
            DpmacId::new(7),
            LinkType::Phy,
            MacAddr::new([2, 0, 0, 0, 0, 7]),
        )
        .with_dpni(ObservedDpni {
            id: DpniId::new(3),
            label: None,
            connected_to: Some(DpmacId::new(7)),
            mac: Some(MAC),
            netdev: None,
            attributes: BTreeMap::new(),
            cfg_observation: Some(observation),
        })
        .with_pool_object(FakeBackend::DEFAULT_ROOT, row(3, "wan0"))
        .with_pool_object(child, row(4, "lan0"))
        .with_container(
            child,
            ObservedContainer {
                state: ContainerState::Populated,
                options: Options {
                    spawn: false,
                    alloc: true,
                    obj_create: true,
                    topology_changes: false,
                },
                label: "neta".into(),
                placement: Container::Root,
                residents: BTreeMap::new(),
            },
        )
}

/// The board whose link reads fail.
fn unreadable_links() -> FakeBackend {
    board().with_link_state_refusal(|| Error::Backend("link state unreadable".to_owned()))
}

/// The board whose connection reads fail.
fn unreadable_connections() -> FakeBackend {
    board().with_connection_refusal(|| Error::Backend("connection unreadable".to_owned()))
}

/// The board whose topology read fails.
fn unobservable() -> FakeBackend {
    board().with_observe_refusal(|| Error::Backend("topology unreadable".to_owned()))
}

/// Runs `object dpni` with `arguments` on `board`, in `format`.
fn dpni(board: fn() -> FakeBackend, format: &str, arguments: &[&str]) -> (Exit, String, String) {
    let mut command = vec!["dpaa2ctl", "--format", format, "object", "dpni"];
    command.extend_from_slice(arguments);
    run_on(&command, BoardOf(board))
}

#[test]
fn show_of_a_root_dpni_reads_its_peer_link_kernel_view_and_attributes() {
    let (code, stdout, stderr) = dpni(board, "table", &["show", "dpni.3"]);
    assert_eq!((code, stderr.as_str()), (Exit::Done, ""));
    assert_eq!(
        stdout,
        format!(
            "id: dpni.3\ncontainer: dprc.1\nlabel: wan0\nplugged: yes\nmac: {MAC}\n\
             connection: connected\npeer: dpmac.7\nlink: down\ndriver: fsl_dpaa2_eth\n\
             interface: eth3\nattributes:\n  options: single_sender,custom_cg\n  num_queues: 8\n  \
             num_tcs: 1\n  mac_filter_entries: 16\n  vlan_filter_entries: 0\n  qos_entries: 0\n  \
             fs_entries: 64\n  num_cgs: 1\n  dist_key_size: unknown\n  num_ceetm_ch: 1\n  \
             num_opr: 0\n"
        )
    );
    snapshot!("show__table", stdout);
    let (code, stdout, _) = dpni(board, "json", &["show", "dpni.3"]);
    assert_eq!(code, Exit::Done);
    let document: serde_json::Value = serde_json::from_str(&stdout).unwrap();
    assert_eq!(document["kind"], "dpni");
    assert_eq!(document["family"], "dpni");
    assert_eq!(document["id"], "dpni.3");
    assert_eq!(document["peer"], "dpmac.7");
    assert_eq!(
        document["attributes"]["options"],
        serde_json::json!(["single_sender", "custom_cg"])
    );
    snapshot!("show__json", stdout);
}

#[test]
fn show_of_a_child_dpni_reads_unknown_mac_and_attributes_and_a_dash_where_nothing_applies() {
    let (code, stdout, stderr) = dpni(board, "table", &["show", "dpni.4"]);
    assert_eq!((code, stderr.as_str()), (Exit::Done, ""));
    assert_eq!(
        stdout,
        "id: dpni.4\ncontainer: dprc.2\nlabel: lan0\nplugged: yes\nmac: unknown\n\
         connection: disconnected\n\
         peer: -\nlink: down\ndriver: -\ninterface: -\nattributes: unknown\n"
    );
    let (code, stdout, _) = dpni(board, "json", &["show", "dpni.4"]);
    assert_eq!(code, Exit::Done);
    let document: serde_json::Value = serde_json::from_str(&stdout).unwrap();
    for key in ["mac", "peer", "driver", "interface", "attributes"] {
        assert_eq!(document[key], serde_json::Value::Null, "{key}");
    }
    assert_eq!(document["connection"], "disconnected");
}

#[test]
fn show_of_a_child_dpni_whose_link_read_fails_is_a_coded_failure() {
    let (code, stdout, stderr) = dpni(unreadable_links, "table", &["show", "dpni.4"]);
    assert_eq!((code, stdout.as_str()), (Exit::Refused, ""));
    assert_eq!(
        stderr,
        "error[E0003]: backend-failure: the command failed: link state unreadable\n"
    );
    snapshot!("show__child_link_read_fails_table", stderr);
    let (code, stdout, stderr) = dpni(unreadable_links, "json", &["show", "dpni.4"]);
    assert_eq!((code, stderr.as_str()), (Exit::Refused, ""));
    let document: serde_json::Value = serde_json::from_str(&stdout).unwrap();
    assert_eq!(document["errors"][0]["code"], "E0003");
    assert_eq!(document["kind"], "error");
    snapshot!("show__child_link_read_fails_json", stdout);
}

#[test]
fn show_of_an_absent_dpni_is_a_coded_refusal() {
    let (code, stdout, stderr) = dpni(board, "table", &["show", "dpni.9"]);
    assert_eq!((code, stdout.as_str()), (Exit::Refused, ""));
    assert_eq!(
        stderr,
        "error[E0415]: object-not-found: dpni.9 is not held by dprc.1\n  object: dpni.9\n"
    );
    snapshot!("show__absent_table", stderr);
    let (code, stdout, stderr) = dpni(board, "json", &["show", "dpni.9"]);
    assert_eq!((code, stderr.as_str()), (Exit::Refused, ""));
    let document: serde_json::Value = serde_json::from_str(&stdout).unwrap();
    assert_eq!(document["errors"][0]["name"], "object-not-found");
    snapshot!("show__absent_json", stdout);
}

#[test]
fn show_takes_only_a_dpni() {
    for object in ["dpmac.1", "3"] {
        let (code, stdout, _) = dpni(board, "table", &["show", object]);
        assert_eq!((code, stdout.as_str()), (Exit::Usage, ""), "{object}");
    }
}

#[test]
fn show_of_a_dpni_whose_connection_read_fails_is_a_coded_failure() {
    let (code, stdout, stderr) = dpni(unreadable_connections, "table", &["show", "dpni.3"]);
    assert_eq!((code, stdout.as_str()), (Exit::Refused, ""));
    assert_eq!(
        stderr,
        "error[E0003]: backend-failure: the command failed: connection unreadable\n"
    );
    snapshot!("show__connection_read_fails_table", stderr);
    let (code, stdout, stderr) = dpni(unreadable_connections, "json", &["show", "dpni.3"]);
    assert_eq!((code, stderr.as_str()), (Exit::Refused, ""));
    let document: serde_json::Value = serde_json::from_str(&stdout).unwrap();
    assert_eq!(document["errors"][0]["code"], "E0003");
    assert_eq!(document["kind"], "error");
    snapshot!("show__connection_read_fails_json", stdout);
}

#[test]
fn show_of_a_root_dpni_on_an_unobservable_board_is_a_coded_failure() {
    let (code, stdout, stderr) = dpni(unobservable, "table", &["show", "dpni.3"]);
    assert_eq!((code, stdout.as_str()), (Exit::Refused, ""));
    assert_eq!(
        stderr,
        "error[E0003]: backend-failure: the command failed: topology unreadable\n"
    );
    let (code, stdout, stderr) = dpni(unobservable, "json", &["show", "dpni.3"]);
    assert_eq!((code, stderr.as_str()), (Exit::Refused, ""));
    let document: serde_json::Value = serde_json::from_str(&stdout).unwrap();
    assert_eq!(document["errors"][0]["code"], "E0003");
    assert_eq!(document["kind"], "error");
}

/// An empty board with one child container, `dprc.2`, made by the board's own create.
fn with_child() -> FakeBackend {
    let board = FakeBackend::new();
    let child = board
        .dprc_create(
            FakeBackend::DEFAULT_ROOT,
            Options::DEFAULT,
            &ConstructName::from("neta"),
        )
        .unwrap();
    assert_eq!(child, DprcId::new(2));
    board
}

/// Runs `object dpni` with `arguments`, in `format`, on a fresh board `fresh` builds and the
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
    let mut command = vec!["dpaa2ctl", "--format", format, "object", "dpni"];
    command.extend_from_slice(arguments);
    let (code, stdout, stderr) = run_on(&command, board.clone());
    (code, stdout, stderr, board)
}

/// Runs a verb that must be refused as a usage error before any board is asked for.
fn usage_error(arguments: &[&str]) -> String {
    let mut command = vec!["dpaa2ctl", "object", "dpni"];
    command.extend_from_slice(arguments);
    let (code, stdout, stderr) = run_on(&command, NoBoard);
    assert_eq!((code, stdout.as_str()), (Exit::Usage, ""), "{stderr}");
    stderr
}

/// The JSON document of `text`.
fn document(text: &str) -> serde_json::Value {
    serde_json::from_str(text).unwrap()
}

#[test]
fn a_root_create_answers_with_the_new_interface_as_read_back() {
    let arguments = ["create", "--label", "wan0"];
    let (code, stdout, stderr, _) = act(FakeBackend::new, "json", &arguments);
    assert_eq!((code, stderr.as_str()), (Exit::Done, ""));
    let created = document(&stdout);
    assert_eq!(created["kind"], "dpni");
    assert_eq!(created["container"], "dprc.1");
    assert_eq!(created["label"], "wan0");
    assert_eq!(created["id"], "dpni.1");
    assert_eq!(created["plugged"], false);
    assert_eq!(
        created["attributes"]["dist_key_size"],
        serde_json::Value::Null
    );
    snapshot!("create__json", stdout);
    let (code, stdout, _, _) = act(FakeBackend::new, "table", &arguments);
    assert_eq!(code, Exit::Done);
    snapshot!("create__table", stdout);
}

#[test]
fn a_create_in_a_child_is_held_there_with_unknown_attributes() {
    let arguments = ["create", "--label", "wan0", "--container", "dprc.2"];
    let (code, stdout, stderr, _) = act(with_child, "json", &arguments);
    assert_eq!((code, stderr.as_str()), (Exit::Done, ""));
    let created = document(&stdout);
    assert_eq!(created["container"], "dprc.2");
    assert_eq!(created["label"], "wan0");
    assert_eq!(created["plugged"], false);
    assert_eq!(created["attributes"], serde_json::Value::Null);
    snapshot!("create__child_json", stdout);
    let (code, stdout, _, _) = act(with_child, "table", &arguments);
    assert_eq!(code, Exit::Done);
    snapshot!("create__child_table", stdout);
}

#[test]
fn a_create_giving_every_option_reads_each_value_back() {
    let arguments = [
        "create",
        "--label",
        "wan0",
        "--options",
        "custom_cg,has_opr,0x80000000",
        "--num-queues",
        "8",
        "--num-tcs",
        "2",
        "--mac-filter-entries",
        "16",
        "--vlan-filter-entries",
        "4",
        "--qos-entries",
        "8",
        "--fs-entries",
        "64",
        "--num-cgs",
        "16",
        "--dist-key-size",
        "24",
        "--num-ceetm-ch",
        "1",
        "--num-opr",
        "4",
    ];
    let (code, stdout, stderr, _) = act(FakeBackend::new, "json", &arguments);
    assert_eq!((code, stderr.as_str()), (Exit::Done, ""));
    assert_eq!(
        document(&stdout)["attributes"],
        serde_json::json!({
            "options": ["custom_cg", "has_opr", "0x80000000"],
            "num_queues": 8,
            "num_tcs": 2,
            "mac_filter_entries": 16,
            "vlan_filter_entries": 4,
            "qos_entries": 8,
            "fs_entries": 64,
            "num_cgs": 16,
            "dist_key_size": null,
            "num_ceetm_ch": 1,
            "num_opr": 4,
        })
    );
    snapshot!("create__every_option_json", stdout);
    let (code, stdout, _, _) = act(FakeBackend::new, "table", &arguments);
    assert_eq!(code, Exit::Done);
    snapshot!("create__every_option_table", stdout);
}

#[test]
fn a_create_without_its_label_is_a_usage_error() {
    let stderr = usage_error(&["create"]);
    assert!(stderr.contains("--label"), "{stderr}");
}

#[test]
fn a_create_number_out_of_range_or_an_unknown_option_is_a_usage_error() {
    let stderr = usage_error(&["create", "--label", "wan0", "--num-tcs", "99"]);
    assert!(stderr.contains("--num-tcs"), "{stderr}");
    let stderr = usage_error(&[
        "create",
        "--label",
        "wan0",
        "--options",
        "single_sender,fast",
    ]);
    assert!(stderr.contains("fast"), "{stderr}");
    let stderr = usage_error(&[
        "create",
        "--label",
        "wan0",
        "--options",
        "custom_cg",
        "--options",
        "has_opr",
    ]);
    assert!(stderr.contains("--options"), "{stderr}");
}

#[test]
fn a_destroy_unlists_the_interface() {
    let (code, stdout, stderr, _) = act(board, "json", &["destroy", "dpni.3"]);
    assert_eq!((code, stderr.as_str()), (Exit::Done, ""));
    let destroyed = document(&stdout);
    assert_eq!(destroyed["kind"], "object_presence");
    assert_eq!(destroyed["listed"], false);
    snapshot!("destroy__json", stdout);
    let (code, stdout, _, _) = act(board, "table", &["destroy", "dpni.3"]);
    assert_eq!(code, Exit::Done);
    snapshot!("destroy__table", stdout);
}

#[test]
fn a_destroy_of_an_absent_interface_is_refused_before_any_act() {
    let (code, stdout, stderr, kept) = act(board, "json", &["destroy", "dpni.9"]);
    assert_eq!((code, stderr.as_str()), (Exit::Refused, ""));
    assert_eq!(document(&stdout)["errors"][0]["code"], "E0415");
    assert_eq!(kept.0.audit(), Vec::<String>::new());
    snapshot!("destroy__absent_json", stdout);
    let (code, stdout, stderr, _) = act(board, "table", &["destroy", "dpni.9"]);
    assert_eq!((code, stdout.as_str()), (Exit::Refused, ""));
    snapshot!("destroy__absent_table", stderr);
}

/// An empty board with dpni.1, made by the board's own root create: unplugged and unconnected.
fn unplugged() -> FakeBackend {
    let board = FakeBackend::new();
    let configuration = DpniCfg {
        root_container: true,
        ..DpniCfg::defaults()
    };
    let created = board
        .create_dpni(&ConstructName::from("wan0"), &configuration)
        .unwrap();
    assert_eq!(created, DpniId::new(1));
    board
}

/// The shown board, with dpni.5 also in the child and unconnected.
fn two_free() -> FakeBackend {
    board().with_pool_object(DprcId::new(2), row(5, "lan1"))
}

/// The shown board, its dpni.4 connected to dpmac.8.
fn facing() -> FakeBackend {
    let board = board();
    board
        .dprc_connect(
            FakeBackend::DEFAULT_ROOT,
            DpniId::new(4),
            ObjectRef::new(Family::Dpmac, 8),
        )
        .unwrap();
    board
}

/// The shown board, whose connect is refused after it connects.
fn connects_then_refuses() -> FakeBackend {
    board().with_connect_refusal_that_connects(|| Error::McStatus { status: 0x6 })
}

#[test]
fn a_connect_to_a_port_answers_with_the_interface_plugged_and_facing_it() {
    let arguments = ["connect", "dpni.1", "dpmac.8"];
    let (code, stdout, stderr, _) = act(unplugged, "json", &arguments);
    assert_eq!((code, stderr.as_str()), (Exit::Done, ""));
    let connected = document(&stdout);
    assert_eq!(connected["plugged"], true);
    assert_eq!(connected["connection"], "connected");
    assert_eq!(connected["peer"], "dpmac.8");
    snapshot!("connect__json", stdout);
    let (code, stdout, _, _) = act(unplugged, "table", &arguments);
    assert_eq!(code, Exit::Done);
    snapshot!("connect__table", stdout);
}

#[test]
fn a_connect_to_another_interface_answers_with_that_peer() {
    let (code, stdout, stderr, _) = act(two_free, "json", &["connect", "dpni.4", "dpni.5"]);
    assert_eq!((code, stderr.as_str()), (Exit::Done, ""));
    let connected = document(&stdout);
    assert_eq!(connected["peer"], "dpni.5");
    assert_eq!(connected["plugged"], true);
}

#[test]
fn a_connect_without_the_plug_leaves_the_interface_unplugged() {
    let arguments = ["connect", "dpni.1", "dpmac.8", "--plug", "false"];
    let (code, stdout, stderr, _) = act(unplugged, "json", &arguments);
    assert_eq!((code, stderr.as_str()), (Exit::Done, ""));
    let connected = document(&stdout);
    assert_eq!(connected["plugged"], false);
    assert_eq!(connected["peer"], "dpmac.8");
}

#[test]
fn a_plug_that_is_not_a_boolean_or_given_twice_is_a_usage_error() {
    let stderr = usage_error(&["connect", "dpni.1", "dpmac.8", "--plug", "maybe"]);
    assert!(stderr.contains("--plug"), "{stderr}");
    let stderr = usage_error(&[
        "connect", "dpni.1", "dpmac.8", "--plug", "true", "--plug", "false",
    ]);
    assert!(stderr.contains("--plug"), "{stderr}");
}

#[test]
fn a_refused_connect_leaves_the_interface_facing_its_first_peer() {
    let arguments = ["connect", "dpni.4", "dpmac.9"];
    let (code, stdout, stderr, _) = act(facing, "json", &arguments);
    assert_eq!((code, stderr.as_str()), (Exit::Refused, ""));
    assert_eq!(document(&stdout)["standing"]["peer"], "dpmac.8");
    snapshot!("connect__refused_json", stdout);
    let (code, stdout, stderr, _) = act(facing, "table", &arguments);
    assert_eq!((code, stdout.as_str()), (Exit::Refused, ""));
    snapshot!("connect__refused_table", stderr);
}

#[test]
fn a_refused_connect_that_connected_is_reported_with_the_connection_it_holds() {
    let arguments = ["connect", "dpni.4", "dpmac.8"];
    let (code, stdout, stderr, _) = act(connects_then_refuses, "json", &arguments);
    assert_eq!((code, stderr.as_str()), (Exit::Failed, ""));
    let failed = document(&stdout);
    assert_eq!(failed["standing"]["connection"], "connected");
    assert_eq!(failed["standing"]["peer"], "dpmac.8");
    snapshot!("connect__refused_connected_json", stdout);
    let (code, stdout, stderr, _) = act(connects_then_refuses, "table", &arguments);
    assert_eq!((code, stdout.as_str()), (Exit::Failed, ""));
    snapshot!("connect__refused_connected_table", stderr);
}

#[test]
fn a_connect_of_an_absent_interface_is_refused_before_any_act() {
    let (code, stdout, stderr, kept) = act(board, "json", &["connect", "dpni.9", "dpmac.8"]);
    assert_eq!((code, stderr.as_str()), (Exit::Refused, ""));
    assert_eq!(document(&stdout)["errors"][0]["code"], "E0415");
    assert_eq!(kept.0.dprc_get_connection(DpniId::new(9)).unwrap(), None);
    assert_eq!(kept.0.audit(), Vec::<String>::new());
}

#[test]
fn a_connect_to_anything_but_a_port_or_an_interface_is_a_usage_error() {
    let stderr = usage_error(&["connect", "dpni.5", "dpsw.0.2"]);
    assert!(
        stderr.contains(
            "dpsw.0.2 is an interface; connect it from its own family: \
             object dpsw connect dpsw.0.2 dpni.N"
        ),
        "{stderr}"
    );
    let stderr = usage_error(&["connect", "dpni.5", "dpbp.1"]);
    assert!(
        stderr.contains(
            "dpbp.1 is a dpbp; a network interface connects to a dpmac or to another dpni"
        ),
        "{stderr}"
    );
    let stderr = usage_error(&["connect", "dpni.5"]);
    assert!(stderr.contains("<PEER>"), "{stderr}");
    let stderr = usage_error(&["connect", "dpni.5", "dpmac.1", "dpmac.2"]);
    assert!(stderr.contains("dpmac.2"), "{stderr}");
}

#[test]
fn a_disconnect_answers_with_the_interface_disconnected() {
    let (code, stdout, stderr, _) = act(facing, "json", &["disconnect", "dpni.4"]);
    assert_eq!((code, stderr.as_str()), (Exit::Done, ""));
    let disconnected = document(&stdout);
    assert_eq!(disconnected["connection"], "disconnected");
    assert_eq!(disconnected["peer"], serde_json::Value::Null);
    snapshot!("disconnect__json", stdout);
    let (code, stdout, _, _) = act(facing, "table", &["disconnect", "dpni.4"]);
    assert_eq!(code, Exit::Done);
    snapshot!("disconnect__table", stdout);
}

#[test]
fn a_disconnect_of_an_absent_interface_is_refused_before_any_act() {
    let (code, stdout, stderr, kept) = act(board, "json", &["disconnect", "dpni.9"]);
    assert_eq!((code, stderr.as_str()), (Exit::Refused, ""));
    assert_eq!(document(&stdout)["errors"][0]["code"], "E0415");
    assert_eq!(kept.0.audit(), Vec::<String>::new());
}

/// The shown board, its dpni.3 reading a MAC of the documentation range.
fn documented() -> FakeBackend {
    let board = board();
    let mac = MacAddr::new([0, 0, 0x5e, 0, 0x53, 3]);
    board.set_mac(DpniId::new(3), mac).unwrap();
    board
}

#[test]
fn a_config_sets_the_label_and_the_mac_and_reads_both_back() {
    let arguments = [
        "config",
        "dpni.3",
        "--label",
        "lan1",
        "--mac",
        "00:00:5e:00:53:09",
    ];
    let (code, stdout, stderr, _) = act(documented, "json", &arguments);
    assert_eq!((code, stderr.as_str()), (Exit::Done, ""));
    let configured = document(&stdout);
    assert_eq!(configured["label"], "lan1");
    assert_eq!(configured["mac"], "00:00:5e:00:53:09");
    snapshot!("config__json", stdout);
    let (code, stdout, _, _) = act(documented, "table", &arguments);
    assert_eq!(code, Exit::Done);
    snapshot!("config__table", stdout);
}

#[test]
fn a_config_needs_a_label_or_a_mac_written_as_one() {
    let stderr = usage_error(&["config", "dpni.3"]);
    assert!(
        stderr.contains("--label") && stderr.contains("--mac"),
        "{stderr}"
    );
    let stderr = usage_error(&["config", "dpni.3", "--mac", "00:00:5e:00:53"]);
    assert!(
        stderr.contains(
            "00:00:5e:00:53 is not a MAC address; write six hex pairs, as 00:00:5e:00:53:07"
        ),
        "{stderr}"
    );
}

#[test]
fn a_config_of_an_absent_interface_is_refused_before_any_act() {
    let arguments = ["config", "dpni.9", "--label", "lan1"];
    let (code, stdout, stderr, kept) = act(documented, "json", &arguments);
    assert_eq!((code, stderr.as_str()), (Exit::Refused, ""));
    assert_eq!(document(&stdout)["errors"][0]["code"], "E0415");
    assert_eq!(kept.0.audit(), Vec::<String>::new());
    snapshot!("config__absent_json", stdout);
    let (code, stdout, stderr, _) = act(documented, "table", &arguments);
    assert_eq!((code, stdout.as_str()), (Exit::Refused, ""));
    snapshot!("config__absent_table", stderr);
}

/// The documented board, whose MAC set is accepted and not applied.
fn mac_not_set() -> FakeBackend {
    documented().with_mac_set_that_does_not_take()
}

/// The documented board, whose label set is accepted and not applied.
fn label_not_set() -> FakeBackend {
    documented().with_label_set_that_does_not_take()
}

#[test]
fn a_set_the_board_does_not_apply_is_refused_with_what_it_reads() {
    for (name, fresh, arguments, code) in [
        (
            "config__mac_not_set_",
            mac_not_set as fn() -> FakeBackend,
            ["config", "dpni.3", "--mac", "00:00:5e:00:53:09"],
            "E0420",
        ),
        (
            "config__label_not_set_",
            label_not_set,
            ["config", "dpni.3", "--label", "lan1"],
            "E0421",
        ),
    ] {
        let (exit, stdout, stderr, _) = act(fresh, "json", &arguments);
        assert_eq!((exit, stderr.as_str()), (Exit::Refused, ""), "{name}");
        let refused = document(&stdout);
        assert_eq!(refused["errors"][0]["code"], code, "{name}");
        assert_eq!(refused["standing"]["label"], "wan0", "{name}");
        assert_eq!(refused["standing"]["mac"], "00:00:5e:00:53:03", "{name}");
        snapshot!(format!("{name}json"), stdout);
        let (exit, stdout, stderr, _) = act(fresh, "table", &arguments);
        assert_eq!((exit, stdout.as_str()), (Exit::Refused, ""), "{name}");
        snapshot!(format!("{name}table"), stderr);
    }
}

/// The companion families the kernel driver needs free beside an interface.
const COMPANIONS: [Family; 4] = [Family::Dpmcp, Family::Dpbp, Family::Dpcon, Family::Dpio];

/// `board` with one free object of each of `families` in the root, and its dpni.3 taken from
/// its driver.
fn unbound(board: FakeBackend, families: &[Family]) -> FakeBackend {
    let label = ConstructName::from("pool");
    for family in families {
        let created = match family {
            Family::Dpmcp => board.dpmcp_create(None, &label),
            Family::Dpbp => board.dpbp_create(None, &label),
            Family::Dpcon => board.dpcon_create(None, Priorities::new(2).unwrap(), &label),
            Family::Dpio => {
                let configuration = DpioCfg {
                    mode: ChannelMode::LocalChannel,
                    priorities: Priorities::new(8).unwrap(),
                };
                board.dpio_create(None, configuration, &label)
            }
            _ => unreachable!("only the companions are seeded"),
        };
        created.unwrap();
    }
    KernelControl::unbind(&board, DpniId::new(3)).unwrap();
    board
}

/// The documented board, its dpni.3 taken from its driver.
fn driverless() -> FakeBackend {
    unbound(documented(), &[])
}

#[test]
fn an_unbind_takes_the_driver_and_a_bind_gives_it_back() {
    let (code, stdout, stderr, _) = act(documented, "json", &["unbind", "dpni.3"]);
    assert_eq!((code, stderr.as_str()), (Exit::Done, ""));
    let unbound = document(&stdout);
    assert_eq!(unbound["driver"], serde_json::Value::Null);
    assert_eq!(unbound["interface"], serde_json::Value::Null);
    snapshot!("unbind__json", stdout);
    let (code, stdout, _, _) = act(documented, "table", &["unbind", "dpni.3"]);
    assert_eq!(code, Exit::Done);
    snapshot!("unbind__table", stdout);
    let (code, stdout, stderr, _) = act(driverless, "json", &["bind", "dpni.3"]);
    assert_eq!((code, stderr.as_str()), (Exit::Done, ""));
    let bound = document(&stdout);
    assert_eq!(bound["driver"], "fsl_dpaa2_eth");
    assert_ne!(bound["interface"], serde_json::Value::Null);
    snapshot!("bind__json", stdout);
    let (code, stdout, _, _) = act(driverless, "table", &["bind", "dpni.3"]);
    assert_eq!(code, Exit::Done);
    snapshot!("bind__table", stdout);
}

/// The documented board, its dpni.3 unbound beside every companion, whose bind does not bind.
fn bind_not_taken() -> FakeBackend {
    unbound(documented().with_bind_that_does_not_bind(), &COMPANIONS)
}

/// The documented board, its dpni.3 unbound beside every companion but a dpcon, whose bind does not
/// bind.
fn bind_short_of_a_dpcon() -> FakeBackend {
    let families = [Family::Dpmcp, Family::Dpbp, Family::Dpio];
    unbound(documented().with_bind_that_does_not_bind(), &families)
}

#[test]
fn a_bind_the_driver_does_not_take_is_refused_naming_what_is_known() {
    for (name, fresh, expected) in [
        (
            "bind__not_bound_",
            bind_not_taken as fn() -> FakeBackend,
            "E0417",
        ),
        ("bind__deferred_", bind_short_of_a_dpcon, "E0418"),
    ] {
        let (code, stdout, stderr, _) = act(fresh, "json", &["bind", "dpni.3"]);
        assert_eq!((code, stderr.as_str()), (Exit::Refused, ""), "{name}");
        let refused = document(&stdout);
        assert_eq!(refused["errors"][0]["code"], expected, "{name}");
        assert_eq!(refused["errors"][0]["act"]["action"], "bind", "{name}");
        assert_eq!(
            refused["standing"]["driver"],
            serde_json::Value::Null,
            "{name}"
        );
        snapshot!(format!("{name}json"), stdout);
        let (code, stdout, stderr, _) = act(fresh, "table", &["bind", "dpni.3"]);
        assert_eq!((code, stdout.as_str()), (Exit::Refused, ""), "{name}");
        snapshot!(format!("{name}table"), stderr);
    }
}

/// The documented board, whose unbind leaves the driver.
fn unbind_leaves_the_driver() -> FakeBackend {
    documented().with_unbind_that_leaves_the_driver()
}

#[test]
fn an_unbind_that_leaves_the_driver_is_refused_naming_it() {
    let (code, stdout, stderr, _) = act(unbind_leaves_the_driver, "json", &["unbind", "dpni.3"]);
    assert_eq!((code, stderr.as_str()), (Exit::Refused, ""));
    let refused = document(&stdout);
    assert_eq!(refused["errors"][0]["code"], "E0419");
    assert_eq!(refused["standing"]["driver"], "fsl_dpaa2_eth");
    snapshot!("unbind__still_bound_json", stdout);
    let (code, stdout, stderr, _) = act(unbind_leaves_the_driver, "table", &["unbind", "dpni.3"]);
    assert_eq!((code, stdout.as_str()), (Exit::Refused, ""));
    snapshot!("unbind__still_bound_table", stderr);
}

/// The unplugged board, whose plug does not take.
fn plug_not_taken() -> FakeBackend {
    unplugged().with_assign_that_does_not_take()
}

/// The shown board, whose connect does not take.
fn connect_not_taken() -> FakeBackend {
    board().with_connect_that_does_not_take()
}

/// The facing board, whose disconnect does not take.
fn disconnect_not_taken() -> FakeBackend {
    facing().with_disconnect_that_does_not_take()
}

#[test]
fn a_wiring_act_the_board_does_not_show_is_refused_with_the_interface_as_it_stands() {
    for (name, fresh, arguments, code, action) in [
        (
            "connect__plug_not_set_",
            plug_not_taken as fn() -> FakeBackend,
            &["connect", "dpni.1", "dpmac.8"][..],
            "E0422",
            "assign",
        ),
        (
            "connect__not_set_",
            connect_not_taken,
            &["connect", "dpni.4", "dpmac.8"],
            "E0423",
            "connect",
        ),
        (
            "disconnect__not_set_",
            disconnect_not_taken,
            &["disconnect", "dpni.4"],
            "E0424",
            "disconnect",
        ),
    ] {
        let (exit, stdout, stderr, board) = act(fresh, "json", arguments);
        assert_eq!((exit, stderr.as_str()), (Exit::Refused, ""), "{name}");
        let refused = document(&stdout);
        assert_eq!(refused["errors"][0]["code"], code, "{name}");
        assert_eq!(refused["errors"][0]["act"]["action"], action, "{name}");
        snapshot!(format!("{name}json"), stdout);
        let (exit, stdout, stderr, _) = act(fresh, "table", arguments);
        assert_eq!((exit, stdout.as_str()), (Exit::Refused, ""), "{name}");
        snapshot!(format!("{name}table"), stderr);
        if name == "connect__plug_not_set_" {
            // A plug that did not take sends no connect.
            assert_eq!(board.0.dprc_get_connection(DpniId::new(1)).unwrap(), None);
        }
    }
}

// The root named as the container is the root: the create takes its root branch.
#[test]
fn on_another_root_a_create_naming_that_root_lands_in_it_unplugged() {
    let arguments = [
        "--root",
        "dprc.5",
        "create",
        "--label",
        "wan0",
        "--container",
        "dprc.5",
    ];
    let (code, stdout, stderr, kept) = act_on(
        || FakeBackend::new().with_root(DprcId::new(5)),
        DprcId::new(5),
        "json",
        &arguments,
    );
    assert_eq!((code, stderr.as_str()), (Exit::Done, ""));
    let created = document(&stdout);
    assert_eq!(created["container"], "dprc.5");
    assert_eq!(created["plugged"], false);
    let listed = kept.0.observe_objects(Some(DprcId::new(5))).unwrap();
    assert!(
        listed
            .iter()
            .any(|row| created["id"] == row.object.to_string() && !row.plugged)
    );
    let [(_, handed)] = &kept.0.created_cfgs()[..] else {
        panic!("expected one root create");
    };
    assert!(handed.root_container);
}
