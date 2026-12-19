//! `object dpsw show` on a fake board with a live switch, a switch whose read omits every line,
//! a switch a child container holds and one whose read fails (nested-cli task 5.6).

use std::collections::BTreeMap;

use dpaa2_api::contract::fake::FakeBackend;
use dpaa2_api::contract::{DpswDetail, DpswIfDetail, DpswIfFace};
use dpaa2_api::core::family::Family;
use dpaa2_api::core::model::{DprcId, ObjectRef};
use dpaa2_api::families::dprc::{ContainerState, Options};
use dpaa2_api::families::dpsw::{
    BroadcastCfg, ComponentType, CounterReadout, DpswCounterRead, DpswOpt, FdbAgingTime,
    FloodingCfg, IfLinkState, MaxFdbEntries, MaxFdbMcGroups, MaxFdbs, MaxVlans, NumIfs,
    ObservedOpts, RawEscape, Taildrop,
};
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

fn row(id: u32, label: &str) -> ObservedPoolObject {
    ObservedPoolObject {
        object: ObjectRef::new(Family::Dpsw, id),
        label: RawLabel::from(label),
        plugged: true,
        drawn: false,
    }
}

fn dpsw(id: u32) -> ObjectRef {
    ObjectRef::new(Family::Dpsw, id)
}

/// A live switch: every attribute, a named option and a raw bit, a connected interface with a
/// known and an unread counter, and a disconnected one with no taildrop block.
fn live() -> DpswDetail {
    let connected = DpswIfDetail {
        face: DpswIfFace::Connected(ObjectRef::new(Family::Dpni, 11)),
        link: Some(IfLinkState::Up),
        taildrop: Some(Taildrop {
            enabled: true,
            units: "BUFFERS".to_owned(),
            threshold: 100,
        }),
        max_frame_length: Some(1522),
        counters: CounterReadout::new(vec![
            ("tx_frames".to_owned(), DpswCounterRead::Known(42)),
            ("rx_frames".to_owned(), DpswCounterRead::Unread),
        ]),
    };
    let disconnected = DpswIfDetail {
        face: DpswIfFace::Disconnected,
        link: Some(IfLinkState::NotApplicable),
        taildrop: None,
        max_frame_length: Some(1522),
        counters: CounterReadout::new(vec![]),
    };
    DpswDetail {
        num_ifs: Some(NumIfs::new(2).unwrap()),
        max_vlans: Some(MaxVlans::new(16).unwrap()),
        max_fdbs: Some(MaxFdbs::new(8).unwrap()),
        max_fdb_entries: Some(MaxFdbEntries::new(1024).unwrap()),
        fdb_aging_time: Some(FdbAgingTime::new(300).unwrap()),
        max_fdb_mc_groups: Some(MaxFdbMcGroups::new(32).unwrap()),
        component_type: Some(ComponentType::CVlan),
        flooding_cfg: Some(FloodingCfg::PerFdb),
        broadcast_cfg: Some(BroadcastCfg::PerFdb),
        mem_size: Some(4096),
        options: Some(
            ObservedOpts::empty()
                .with_named(DpswOpt::CtrlIfDis)
                .with_escape(RawEscape::new(0x200)),
        ),
        ifaces: BTreeMap::from([(0, connected), (1, disconnected)]),
    }
}

/// A switch whose read omits every attribute line and the options line, with one interface
/// whose face cannot be judged.
fn omitted() -> DpswDetail {
    let unobservable = DpswIfDetail {
        face: DpswIfFace::Unobservable,
        link: None,
        taildrop: None,
        max_frame_length: None,
        counters: CounterReadout::new(vec![]),
    };
    DpswDetail {
        num_ifs: None,
        max_vlans: None,
        max_fdbs: None,
        max_fdb_entries: None,
        fdb_aging_time: None,
        max_fdb_mc_groups: None,
        component_type: None,
        flooding_cfg: None,
        broadcast_cfg: None,
        mem_size: None,
        options: None,
        ifaces: BTreeMap::from([(0, unobservable)]),
    }
}

/// The root holds the live dpsw.3, the omitted-lines dpsw.7 and dpsw.9, whose read fails for
/// want of a detail; the child dprc.2 holds dpsw.5, labelled.
fn board() -> FakeBackend {
    let child = DprcId::new(2);
    FakeBackend::new()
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
        .with_pool_object(DprcId::ROOT, row(3, ""))
        .with_pool_object(DprcId::ROOT, row(7, ""))
        .with_pool_object(DprcId::ROOT, row(9, ""))
        .with_pool_object(child, row(5, "fabric0"))
        .with_dpsw_detail(dpsw(3), live())
        .with_dpsw_detail(dpsw(7), omitted())
        .with_dpsw_detail(dpsw(5), live())
}

/// Runs `object dpsw` with `arguments` on the board, in `format`.
fn run(format: &str, arguments: &[&str]) -> (Exit, String, String) {
    let mut command = vec!["dpaa2ctl", "--format", format, "object", "dpsw"];
    command.extend_from_slice(arguments);
    run_on(&command, BoardOf(board))
}

fn json(stdout: &str) -> serde_json::Value {
    serde_json::from_str(stdout).unwrap()
}

#[test]
fn show_reads_attributes_options_interfaces_and_counters_of_a_live_switch() {
    let (code, stdout, stderr) = run("table", &["show", "dpsw.3"]);
    assert_eq!((code, stderr.as_str()), (Exit::Done, ""));
    assert!(
        stdout.starts_with(
            "id: dpsw.3\ncontainer: dprc.1\nlabel: -\nplugged: yes\nnum_ifs: 2\nmax_vlans: 16\n\
             max_fdbs: 8\nmax_fdb_entries: 1024\nfdb_aging_time: 300\nmax_fdb_mc_groups: 32\n\
             component_type: c_vlan\nflooding_cfg: per_fdb\nbroadcast_cfg: per_fdb\n\
             mem_size: 4096\noptions: ctrl_if_dis,0x200\ninterfaces: 2\n"
        ),
        "{stdout}"
    );
    let line = |start: &str| {
        stdout
            .lines()
            .find(|line| line.starts_with(start))
            .unwrap_or_else(|| panic!("no line {start}: {stdout}"))
            .split_whitespace()
            .collect::<Vec<_>>()
    };
    assert_eq!(
        line("  INTERFACE  ENDPOINT"),
        [
            "INTERFACE",
            "ENDPOINT",
            "LINK",
            "TAILDROP",
            "TAILDROP_THRESHOLD",
            "TAILDROP_UNITS",
            "MAX_FRAME_LENGTH"
        ]
    );
    assert_eq!(
        line("  dpsw.3.0  "),
        [
            "dpsw.3.0", "dpni.11", "up", "enabled", "100", "buffers", "1522"
        ]
    );
    assert_eq!(
        line("  dpsw.3.1  "),
        [
            "dpsw.3.1", "-", "n/a", "unknown", "unknown", "unknown", "1522"
        ]
    );
    assert!(
        stdout.ends_with(
            "counters: 2\n  INTERFACE  COUNTER    VALUE\n  dpsw.3.0   tx_frames  42\n  \
             dpsw.3.0   rx_frames  unknown\n"
        ),
        "{stdout}"
    );
    assert!(!stdout.contains("drawn"), "{stdout}");
    snapshot!("show__table", stdout);
    let (code, stdout, stderr) = run("json", &["show", "dpsw.3"]);
    assert_eq!((code, stderr.as_str()), (Exit::Done, ""));
    let document = json(&stdout);
    assert_eq!(document["kind"], "dpsw");
    assert_eq!(document["schema_version"], 1);
    assert_eq!(document["id"], "dpsw.3");
    assert_eq!(document["num_ifs"], 2);
    assert_eq!(document["component_type"], "c_vlan");
    assert_eq!(
        document["options"],
        serde_json::json!(["ctrl_if_dis", "0x200"])
    );
    assert_eq!(
        document["interfaces"][0],
        serde_json::json!({
            "interface": "dpsw.3.0",
            "connection": "connected",
            "endpoint": "dpni.11",
            "link": "up",
            "taildrop": {"enabled": true, "threshold": 100, "units": "buffers"},
            "max_frame_length": 1522,
            "counters": [
                {"counter": "tx_frames", "value": 42},
                {"counter": "rx_frames", "value": null},
            ],
        })
    );
    assert_eq!(document["interfaces"][1]["connection"], "disconnected");
    assert_eq!(
        document["interfaces"][1]["endpoint"],
        serde_json::Value::Null
    );
    assert_eq!(document["interfaces"][1]["link"], "n/a");
    assert_eq!(
        document["interfaces"][1]["taildrop"],
        serde_json::Value::Null
    );
    assert_eq!(document["interfaces"][1]["counters"], serde_json::json!([]));
    assert!(document.get("counters").is_none(), "{stdout}");
    assert!(document.get("drawn").is_none(), "{stdout}");
    snapshot!("show__json", stdout);
}

#[test]
fn show_of_a_switch_whose_read_omits_every_line_reads_unknown() {
    let (code, stdout, stderr) = run("table", &["show", "dpsw.7"]);
    assert_eq!((code, stderr.as_str()), (Exit::Done, ""));
    for key in [
        "num_ifs",
        "max_vlans",
        "max_fdbs",
        "max_fdb_entries",
        "fdb_aging_time",
        "max_fdb_mc_groups",
        "component_type",
        "flooding_cfg",
        "broadcast_cfg",
        "mem_size",
        "options",
    ] {
        assert!(
            stdout.contains(&format!("\n{key}: unknown\n")),
            "{key}: {stdout}"
        );
    }
    let interface: Vec<&str> = stdout
        .lines()
        .find(|line| line.starts_with("  dpsw.7.0"))
        .unwrap()
        .split_whitespace()
        .collect();
    assert_eq!(
        interface,
        [
            "dpsw.7.0", "unknown", "unknown", "unknown", "unknown", "unknown", "unknown"
        ]
    );
    assert!(
        !stdout.contains(": 0\n") && !stdout.contains(": \n"),
        "{stdout}"
    );
    assert!(stdout.ends_with("counters: none\n"), "{stdout}");
    snapshot!("show__unknown_table", stdout);
    let (code, stdout, stderr) = run("json", &["show", "dpsw.7"]);
    assert_eq!((code, stderr.as_str()), (Exit::Done, ""));
    let document = json(&stdout);
    assert_eq!(document["num_ifs"], serde_json::Value::Null);
    assert_eq!(document["options"], serde_json::Value::Null);
    assert_eq!(
        document["interfaces"][0],
        serde_json::json!({
            "interface": "dpsw.7.0",
            "connection": null,
            "endpoint": null,
            "link": null,
            "taildrop": null,
            "max_frame_length": null,
            "counters": [],
        })
    );
    snapshot!("show__unknown_json", stdout);
}

#[test]
fn show_of_a_switch_a_child_holds_reads_from_that_container() {
    let (code, stdout, stderr) = run("table", &["show", "dpsw.5"]);
    assert_eq!((code, stderr.as_str()), (Exit::Done, ""));
    assert!(
        stdout.starts_with(
            "id: dpsw.5\ncontainer: dprc.2\nlabel: fabric0\nplugged: yes\nnum_ifs: 2\n"
        ),
        "{stdout}"
    );
    assert!(
        stdout.contains("\n  dpsw.5.0   tx_frames  42\n"),
        "{stdout}"
    );
}

#[test]
fn a_failing_switch_read_is_a_coded_failure() {
    let (code, stdout, stderr) = run("table", &["show", "dpsw.9"]);
    assert_eq!((code, stdout.as_str()), (Exit::Refused, ""));
    assert_eq!(
        stderr,
        "error[E0003]: backend-failure: the command failed: fake: no dpsw dpsw.9\n"
    );
    let (code, stdout, stderr) = run("json", &["show", "dpsw.9"]);
    assert_eq!((code, stderr.as_str()), (Exit::Refused, ""));
    let document = json(&stdout);
    assert_eq!(document["kind"], "error");
    assert_eq!(document["errors"][0]["code"], "E0003");
}

#[test]
fn show_of_an_absent_dpsw_is_a_coded_refusal() {
    let (code, stdout, stderr) = run("table", &["show", "dpsw.4"]);
    assert_eq!((code, stdout.as_str()), (Exit::Refused, ""));
    assert_eq!(
        stderr,
        "error[E0415]: object-not-found: dpsw.4 is not held by dprc.1\n  object: dpsw.4\n"
    );
    snapshot!("show__absent_table", stderr);
    let (code, stdout, stderr) = run("json", &["show", "dpsw.4"]);
    assert_eq!((code, stderr.as_str()), (Exit::Refused, ""));
    assert_eq!(json(&stdout)["errors"][0]["name"], "object-not-found");
    snapshot!("show__absent_json", stdout);
}

#[test]
fn show_takes_only_a_dpsw() {
    for arguments in [
        &["show", "dpni.3"][..],
        &["show", "dpsw.3", "--container", "dprc.2"],
    ] {
        let (code, stdout, _) = run("table", arguments);
        assert_eq!((code, stdout.as_str()), (Exit::Usage, ""), "{arguments:?}");
    }
}
