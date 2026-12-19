//! `object dpni show` on a fake board with a dpni in the root and one in a child container
//! (nested-cli task 5.2).

use std::collections::BTreeMap;

use dpaa2_api::contract::fake::FakeBackend;
use dpaa2_api::core::error::Error;
use dpaa2_api::core::family::Family;
use dpaa2_api::core::model::{DpmacId, DpniId, DprcId, LinkType, MacAddr, ObjectRef, ObservedDpni};
use dpaa2_api::families::dpni::{
    DpniObservation, DpniOpt, FsEntries, MacFilterEntries, NumCeetmCh, NumCgs, NumOpr, NumQueues,
    NumTcs, OptionMask, QosEntries, VlanFilterEntries,
};
use dpaa2_api::families::dprc::{ContainerState, Options};
use dpaa2_api::families::pool_lifecycle::{ObservedPoolObject, RawLabel};
use dpaa2_api::intent::compiled::Container;
use dpaa2_api::plan::dprc::ObservedContainer;
use dpaa2_cli::error::exit::Exit;

use crate::common::{BoardOf, run_on};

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
        .with_pool_object(DprcId::ROOT, row(3, "wan0"))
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
            "id: dpni.3\ncontainer: dprc.1\nlabel: wan0\nmac: {MAC}\n\
             connection: connected\npeer: dpmac.7\nlink: down\ndriver: fsl_dpaa2_eth\n\
             interface: eth3\nattributes:\n  options: single_sender,custom_cg\n  num_queues: 8\n  \
             num_tcs: 1\n  mac_filter_entries: 16\n  vlan_filter_entries: 0\n  qos_entries: 0\n  \
             fs_entries: 64\n  num_cgs: 1\n  num_ceetm_ch: 1\n  num_opr: 0\n"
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
        "id: dpni.4\ncontainer: dprc.2\nlabel: lan0\nmac: unknown\nconnection: disconnected\n\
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
