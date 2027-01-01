//! `object dpsw show` on a fake board with a live switch, a switch whose read omits every line,
//! a switch a child container holds and one whose read fails (nested-cli task 5.6), and the
//! verbs that create, destroy, label, connect, disconnect and unbind switches on a board the
//! test keeps (object-mutations task 3.3).

use std::collections::{BTreeMap, BTreeSet};

use dpaa2_api::contract::fake::FakeBackend;
use dpaa2_api::contract::{DpswDetail, DpswIfDetail, DpswIfFace, McControl};
use dpaa2_api::core::family::Family;
use dpaa2_api::core::model::{DpniId, DprcId, ObjectRef};
use dpaa2_api::core::types::ConstructName;
use dpaa2_api::families::dpni::DpniCfg;
use dpaa2_api::families::dprc::{ContainerState, Options};
use dpaa2_api::families::dpsw::{
    BroadcastCfg, ComponentType, CounterReadout, DpswCounterRead, DpswOpt, FdbAgingTime,
    FloodingCfg, IfLinkState, MaxFdbEntries, MaxFdbMcGroups, MaxFdbs, MaxVlans, NumIfs,
    ObservedOpts, RawEscape, Taildrop,
};
use dpaa2_api::families::dpsw::{
    DEFAULT_FDB_AGING_TIME, DEFAULT_MAX_FDB_ENTRIES, DEFAULT_MAX_FDB_MC_GROUPS, DEFAULT_MAX_VLANS,
};
use dpaa2_api::families::pool_lifecycle::{ObservedPoolObject, RawDriver, RawLabel};
use dpaa2_api::intent::compiled::Container;
use dpaa2_api::plan::dprc::ObservedContainer;
use dpaa2_cli::error::exit::Exit;
use dpaa2_tools::orchestration::mutation::families::dpsw::{InterfaceCount, SwitchCreate};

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
        .with_pool_object(FakeBackend::DEFAULT_ROOT, row(3, ""))
        .with_pool_object(FakeBackend::DEFAULT_ROOT, row(7, ""))
        .with_pool_object(FakeBackend::DEFAULT_ROOT, row(9, ""))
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
            "id: dpsw.3\ncontainer: dprc.1\nlabel: -\nplugged: yes\ndriver: -\nnum_ifs: 2\n\
             max_vlans: 16\n\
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
            "id: dpsw.5\ncontainer: dprc.2\nlabel: fabric0\nplugged: yes\ndriver: -\n\
             num_ifs: 2\n"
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

/// Runs `object dpsw` with `arguments`, in `format`, on a fresh board `fresh` builds and the
/// test keeps: the exit, stdout, stderr and the board as the run left it.
fn act(
    fresh: fn() -> FakeBackend,
    format: &str,
    arguments: &[&str],
) -> (Exit, String, String, Kept) {
    let board = Kept::new(fresh());
    let mut command = vec!["dpaa2ctl", "--format", format, "object", "dpsw"];
    command.extend_from_slice(arguments);
    let (code, stdout, stderr) = run_on(&command, board.clone());
    (code, stdout, stderr, board)
}

/// Runs a verb that must be refused as a usage error before any board is asked for: its stderr.
fn usage_error(arguments: &[&str]) -> String {
    let mut command = vec!["dpaa2ctl", "object", "dpsw"];
    command.extend_from_slice(arguments);
    let (code, stdout, stderr) = run_on(&command, NoBoard);
    assert_eq!((code, stdout.as_str()), (Exit::Usage, ""), "{stderr}");
    stderr
}

/// The row the root lists for `object` on the kept board.
fn listed(kept: &Kept, object: &str) -> Option<ObservedPoolObject> {
    kept.0
        .observe_objects(None)
        .unwrap()
        .into_iter()
        .find(|row| row.object.to_string() == object)
}

/// Whether the kept board was sent an act whose audit entry starts with `act`.
fn sent(kept: &Kept, act: &str) -> bool {
    kept.0.audit().iter().any(|entry| entry.starts_with(act))
}

#[test]
fn a_create_with_only_the_interface_count_takes_the_engine_values() {
    let arguments = ["create", "--label", "sw0", "--num-ifs", "3"];
    let (code, stdout, stderr, kept) = act(FakeBackend::new, "json", &arguments);
    assert_eq!((code, stderr.as_str()), (Exit::Done, ""));
    let created = json(&stdout);
    assert_eq!(created["id"], "dpsw.0");
    assert_eq!(created["label"], "sw0");
    assert_eq!(created["plugged"], false);
    assert_eq!(created["driver"], serde_json::Value::Null);
    assert_eq!(created["num_ifs"], 3);
    assert_eq!(created["max_vlans"], DEFAULT_MAX_VLANS);
    assert_eq!(created["max_fdbs"], 3);
    assert_eq!(created["max_fdb_entries"], DEFAULT_MAX_FDB_ENTRIES);
    assert_eq!(created["fdb_aging_time"], DEFAULT_FDB_AGING_TIME);
    assert_eq!(created["max_fdb_mc_groups"], DEFAULT_MAX_FDB_MC_GROUPS);
    assert_eq!(created["component_type"], "c_vlan");
    assert_eq!(created["flooding_cfg"], "per_fdb");
    assert_eq!(created["broadcast_cfg"], "per_fdb");
    assert_eq!(created["options"], serde_json::json!([]));
    let interfaces: Vec<&serde_json::Value> = created["interfaces"]
        .as_array()
        .unwrap()
        .iter()
        .map(|interface| &interface["interface"])
        .collect();
    assert_eq!(interfaces, ["dpsw.0.0", "dpsw.0.1", "dpsw.0.2"]);
    let row = listed(&kept, "dpsw.0").expect("the root lists the switch");
    assert_eq!((row.label.as_str(), row.plugged), ("sw0", false));
    snapshot!("create__json", stdout);
    let (code, stdout, _, _) = act(FakeBackend::new, "table", &arguments);
    assert_eq!(code, Exit::Done);
    snapshot!("create__table", stdout);
}

#[test]
fn a_create_giving_every_option_reads_each_back() {
    let arguments = [
        "create",
        "--label",
        "sw0",
        "--num-ifs",
        "4",
        "--options",
        "flooding_dis,lag_dis",
        "--max-vlans",
        "8",
        "--max-fdbs",
        "6",
        "--max-fdb-entries",
        "2048",
        "--fdb-aging-time",
        "100",
        "--max-fdb-mc-groups",
        "16",
        "--component-type",
        "s-vlan",
    ];
    let (code, stdout, stderr, _) = act(FakeBackend::new, "json", &arguments);
    assert_eq!((code, stderr.as_str()), (Exit::Done, ""));
    let created = json(&stdout);
    assert_eq!(created["num_ifs"], 4);
    assert_eq!(created["max_vlans"], 8);
    assert_eq!(created["max_fdbs"], 6);
    assert_eq!(created["max_fdb_entries"], 2048);
    assert_eq!(created["fdb_aging_time"], 100);
    assert_eq!(created["max_fdb_mc_groups"], 16);
    assert_eq!(created["component_type"], "s_vlan");
    assert_eq!(
        created["options"],
        serde_json::json!(["flooding_dis", "lag_dis"])
    );
    snapshot!("create__every_option_json", stdout);
    let (code, stdout, _, _) = act(FakeBackend::new, "table", &arguments);
    assert_eq!(code, Exit::Done);
    snapshot!("create__every_option_table", stdout);
}

/// Runs the create `words` on an empty board: a usage error that sends nothing; its stderr.
fn refused(words: &[&str]) -> String {
    let (code, stdout, stderr, kept) = act(FakeBackend::new, "table", words);
    assert_eq!((code, stdout.as_str()), (Exit::Usage, ""), "{stderr}");
    assert_eq!(kept.0.observe_objects(None).unwrap(), Vec::new());
    assert_eq!(kept.0.audit(), Vec::<String>::new());
    stderr
}

#[test]
fn a_create_without_its_interface_count_is_a_usage_error() {
    let stderr = refused(&["create", "--label", "sw0"]);
    assert!(stderr.contains("--num-ifs"), "{stderr}");
}

#[test]
fn an_interface_count_out_of_range_is_a_usage_error() {
    for count in ["0", "256"] {
        let stderr = refused(&["create", "--label", "sw0", "--num-ifs", count]);
        let sentence = format!("{count} is outside 1 to {}", InterfaceCount::HI);
        assert!(stderr.contains(&sentence), "{stderr}");
        if count == "256" {
            snapshot!("create__interfaces_out_of_range_table", stderr);
        }
    }
}

// The check runs once each value is parsed, so its usage line names the whole command.
#[test]
fn fewer_forwarding_tables_than_interfaces_is_a_usage_error() {
    let words = [
        "create",
        "--label",
        "sw0",
        "--num-ifs",
        "2",
        "--max-fdbs",
        "1",
    ];
    let stderr = refused(&words);
    assert!(
        stderr.starts_with(
            "error: --max-fdbs says 1 and --num-ifs says 2; give one forwarding table per \
             interface or more\n"
        ),
        "{stderr}"
    );
    assert!(
        stderr.contains("Usage: dpaa2ctl object dpsw create "),
        "{stderr}"
    );
    snapshot!("create__tables_table", stderr);
}

#[test]
fn an_unknown_or_withheld_option_word_is_a_usage_error() {
    for word in ["bogus", "ctrl_if_dis"] {
        let words = [
            "create",
            "--label",
            "sw0",
            "--num-ifs",
            "2",
            "--options",
            word,
        ];
        let stderr = refused(&words);
        assert!(stderr.contains(word), "{stderr}");
        if word == "ctrl_if_dis" {
            snapshot!("create__withheld_option_table", stderr);
        }
    }
}

/// The interface count of a switch the board itself creates.
fn values(num_ifs: u16) -> SwitchCreate {
    SwitchCreate {
        num_ifs: InterfaceCount::new(num_ifs).unwrap(),
        options: BTreeSet::new(),
        max_vlans: None,
        max_fdbs: None,
        max_fdb_entries: None,
        fdb_aging_time: None,
        max_fdb_mc_groups: None,
        component_type: None,
    }
}

/// An empty board with dpsw.0, labelled sw0, of two interfaces, made by the board's own create
/// in the root and left unplugged, and dpni.1, labelled eth0, likewise unplugged.
fn switch() -> FakeBackend {
    let board = FakeBackend::new();
    let configuration = values(2).configuration().unwrap();
    let created = board
        .create_dpsw_in(None, &configuration, &ConstructName::from("sw0"))
        .unwrap();
    assert_eq!(created, dpsw(0));
    let configuration = DpniCfg {
        root_container: true,
        ..DpniCfg::defaults()
    };
    let interface = board
        .create_dpni(&ConstructName::from("eth0"), &configuration)
        .unwrap();
    assert_eq!(interface, DpniId::new(1));
    board
}

/// The driver the kernel binds a switch to.
fn driver() -> RawDriver {
    RawDriver::from("fsl_dpaa2_switch")
}

/// The switch board, its dpsw.0 bound to the kernel driver.
fn bound() -> FakeBackend {
    switch().with_bound_object(dpsw(0), driver())
}

#[test]
fn a_destroy_unlists_the_switch() {
    let (code, stdout, stderr, kept) = act(switch, "json", &["destroy", "dpsw.0"]);
    assert_eq!((code, stderr.as_str()), (Exit::Done, ""));
    let destroyed = json(&stdout);
    assert_eq!(destroyed["kind"], "object_presence");
    assert_eq!(destroyed["listed"], false);
    assert_eq!(listed(&kept, "dpsw.0"), None);
    snapshot!("destroy__json", stdout);
    let (code, stdout, _, _) = act(switch, "table", &["destroy", "dpsw.0"]);
    assert_eq!(code, Exit::Done);
    snapshot!("destroy__table", stdout);
}

#[test]
fn a_destroy_of_a_bound_switch_is_refused_naming_the_destroy() {
    let (code, stdout, stderr, kept) = act(bound, "json", &["destroy", "dpsw.0"]);
    assert_eq!((code, stderr.as_str()), (Exit::Refused, ""));
    let refused = json(&stdout);
    assert_eq!(refused["errors"][0]["act"]["action"], "destroy");
    assert!(listed(&kept, "dpsw.0").is_some());
    snapshot!("destroy__bound_json", stdout);
    let (code, stdout, stderr, _) = act(bound, "table", &["destroy", "dpsw.0"]);
    assert_eq!((code, stdout.as_str()), (Exit::Refused, ""));
    snapshot!("destroy__bound_table", stderr);
}

#[test]
fn a_config_sets_the_label_and_reads_it_back() {
    let arguments = ["config", "dpsw.0", "--label", "sw1"];
    let (code, stdout, stderr, kept) = act(switch, "json", &arguments);
    assert_eq!((code, stderr.as_str()), (Exit::Done, ""));
    assert_eq!(json(&stdout)["label"], "sw1");
    assert_eq!(listed(&kept, "dpsw.0").unwrap().label.as_str(), "sw1");
    snapshot!("config__json", stdout);
    let (code, stdout, _, _) = act(switch, "table", &arguments);
    assert_eq!(code, Exit::Done);
    snapshot!("config__table", stdout);
}

/// The switch board, whose wire label set is accepted and not applied.
fn label_not_set() -> FakeBackend {
    switch().with_wire_label_set_that_does_not_take()
}

#[test]
fn a_label_the_board_does_not_apply_is_refused_with_what_it_reads() {
    let arguments = ["config", "dpsw.0", "--label", "sw1"];
    let (code, stdout, stderr, _) = act(label_not_set, "json", &arguments);
    assert_eq!((code, stderr.as_str()), (Exit::Refused, ""));
    let refused = json(&stdout);
    assert_eq!(refused["errors"][0]["code"], "E0421");
    assert_eq!(refused["standing"]["label"], "sw0");
    snapshot!("config__label_not_set_json", stdout);
    let (code, stdout, stderr, _) = act(label_not_set, "table", &arguments);
    assert_eq!((code, stdout.as_str()), (Exit::Refused, ""));
    snapshot!("config__label_not_set_table", stderr);
}

/// Whether the root lists `object` plugged on the kept board.
fn plugged(kept: &Kept, object: &str) -> bool {
    listed(kept, object).unwrap().plugged
}

#[test]
fn a_connect_to_a_network_interface_plugs_it_and_shows_the_switch_interface_facing_it() {
    let arguments = ["connect", "dpsw.0.1", "dpni.1"];
    let (code, stdout, stderr, kept) = act(switch, "json", &arguments);
    assert_eq!((code, stderr.as_str()), (Exit::Done, ""));
    let connected = json(&stdout);
    assert_eq!(connected["id"], "dpsw.0");
    assert_eq!(connected["plugged"], false);
    assert_eq!(connected["interfaces"][1]["interface"], "dpsw.0.1");
    assert_eq!(connected["interfaces"][1]["connection"], "connected");
    assert_eq!(connected["interfaces"][1]["endpoint"], "dpni.1");
    assert_eq!(
        connected["interfaces"][0]["endpoint"],
        serde_json::Value::Null
    );
    assert!(plugged(&kept, "dpni.1"));
    assert!(!plugged(&kept, "dpsw.0"));
    snapshot!("connect__json", stdout);
    let (code, stdout, _, _) = act(switch, "table", &arguments);
    assert_eq!(code, Exit::Done);
    snapshot!("connect__table", stdout);
}

#[test]
fn a_connect_without_the_plug_leaves_the_network_interface_unplugged() {
    let arguments = ["connect", "dpsw.0.0", "dpni.1", "--plug", "false"];
    let (code, stdout, stderr, kept) = act(switch, "json", &arguments);
    assert_eq!((code, stderr.as_str()), (Exit::Done, ""));
    assert_eq!(json(&stdout)["interfaces"][0]["endpoint"], "dpni.1");
    assert!(!plugged(&kept, "dpni.1"));
}

#[test]
fn a_connect_to_a_port_shows_the_switch_interface_facing_it() {
    let (code, stdout, stderr, _) = act(switch, "json", &["connect", "dpsw.0.0", "dpmac.7"]);
    assert_eq!((code, stderr.as_str()), (Exit::Done, ""));
    assert_eq!(json(&stdout)["interfaces"][0]["endpoint"], "dpmac.7");
}

#[test]
fn a_connect_past_the_last_interface_is_refused_before_any_act() {
    let arguments = ["connect", "dpsw.0.2", "dpmac.7"];
    let (code, stdout, stderr, kept) = act(switch, "json", &arguments);
    assert_eq!((code, stderr.as_str()), (Exit::Refused, ""));
    assert_eq!(json(&stdout)["errors"][0]["code"], "E0142");
    assert!(!sent(&kept, "connect_switch_port"));
    snapshot!("connect__past_the_last_interface_json", stdout);
    let (code, stdout, stderr, _) = act(switch, "table", &arguments);
    assert_eq!((code, stdout.as_str()), (Exit::Refused, ""));
    assert!(
        stderr.contains(
            "the switch was created with 2 interfaces, numbered from 0, and that count cannot \
             change; asked for: 2"
        ),
        "{stderr}"
    );
    snapshot!("connect__past_the_last_interface_table", stderr);
}

/// The switch board, whose switch connect is accepted and not applied.
fn connect_not_taken() -> FakeBackend {
    switch().with_interface_connect_that_does_not_take()
}

/// The switch board, its dpsw.0.1 connected to dpmac.7.
fn facing() -> FakeBackend {
    let board = switch();
    board
        .connect_switch_port(
            FakeBackend::DEFAULT_ROOT,
            dpsw(0),
            1,
            ObjectRef::new(Family::Dpmac, 7),
        )
        .unwrap();
    board
}

/// The facing board, whose switch disconnect is accepted and not applied.
fn disconnect_not_taken() -> FakeBackend {
    facing().with_interface_disconnect_that_does_not_take()
}

#[test]
fn a_wiring_act_the_board_does_not_show_is_refused_naming_the_switch_interface() {
    for (name, fresh, arguments, code, action) in [
        (
            "connect__not_set_",
            connect_not_taken as fn() -> FakeBackend,
            &["connect", "dpsw.0.1", "dpmac.7"][..],
            "E0423",
            "connect",
        ),
        (
            "disconnect__not_set_",
            disconnect_not_taken,
            &["disconnect", "dpsw.0.1"],
            "E0424",
            "disconnect",
        ),
    ] {
        let (exit, stdout, stderr, _) = act(fresh, "json", arguments);
        assert_eq!((exit, stderr.as_str()), (Exit::Refused, ""), "{name}");
        let refused = json(&stdout);
        assert_eq!(refused["errors"][0]["code"], code, "{name}");
        assert_eq!(refused["errors"][0]["act"]["action"], action, "{name}");
        snapshot!(format!("{name}json"), stdout);
        let (exit, stdout, stderr, _) = act(fresh, "table", arguments);
        assert_eq!((exit, stdout.as_str()), (Exit::Refused, ""), "{name}");
        assert!(stderr.contains("dpsw.0.1"), "{name}: {stderr}");
        snapshot!(format!("{name}table"), stderr);
    }
}

#[test]
fn a_connect_names_a_switch_interface_then_a_network_interface_or_a_port() {
    let stderr = usage_error(&["connect", "dpsw.0", "dpni.1"]);
    assert!(
        stderr.contains("dpsw.0 names no interface; write a switch interface as dpsw.N.I"),
        "{stderr}"
    );
    snapshot!("connect__no_interface_table", stderr);
    let stderr = usage_error(&["connect", "dpni.1.0", "dpmac.7"]);
    assert!(
        stderr.contains("dpni.1 is a dpni; write a switch interface as dpsw.N.I"),
        "{stderr}"
    );
    snapshot!("connect__other_family_table", stderr);
    let stderr = usage_error(&["connect", "dpsw.0.0", "dpsw.1"]);
    assert!(
        stderr.contains("dpsw.1 is a dpsw; a switch interface connects to a dpni or to a dpmac"),
        "{stderr}"
    );
    snapshot!("connect__peer_family_table", stderr);
    let stderr = usage_error(&["connect", "dpsw.0.0", "dpni.1.0"]);
    assert!(
        stderr.contains("a dpni has no interfaces; it is written dpni.N"),
        "{stderr}"
    );
    let stderr = usage_error(&["connect", "dpsw.0.0", "dpsw.1.0"]);
    assert!(
        stderr.contains(
            "dpsw.1.0 is an interface; connect it from its own family: \
             object dpsw connect dpsw.1.0 dpni.N"
        ),
        "{stderr}"
    );
    let stderr = usage_error(&["disconnect", "dpsw.0"]);
    assert!(stderr.contains("dpsw.0 names no interface"), "{stderr}");
}

#[test]
fn a_disconnect_shows_the_switch_interface_facing_nothing() {
    let (code, stdout, stderr, _) = act(facing, "json", &["disconnect", "dpsw.0.1"]);
    assert_eq!((code, stderr.as_str()), (Exit::Done, ""));
    let disconnected = json(&stdout);
    assert_eq!(disconnected["interfaces"][1]["connection"], "disconnected");
    assert_eq!(
        disconnected["interfaces"][1]["endpoint"],
        serde_json::Value::Null
    );
    snapshot!("disconnect__json", stdout);
    let (code, stdout, _, _) = act(facing, "table", &["disconnect", "dpsw.0.1"]);
    assert_eq!(code, Exit::Done);
    snapshot!("disconnect__table", stdout);
}

#[test]
fn an_unbind_takes_the_switch_from_its_driver() {
    let (code, stdout, stderr, _) = act(bound, "json", &["unbind", "dpsw.0"]);
    assert_eq!((code, stderr.as_str()), (Exit::Done, ""));
    assert_eq!(json(&stdout)["driver"], serde_json::Value::Null);
    snapshot!("unbind__json", stdout);
    let (code, stdout, _, _) = act(bound, "table", &["unbind", "dpsw.0"]);
    assert_eq!(code, Exit::Done);
    snapshot!("unbind__table", stdout);
}

/// The bound board, whose unbind leaves the driver.
fn unbind_leaves_the_driver() -> FakeBackend {
    bound().with_object_unbind_that_leaves_the_driver()
}

#[test]
fn an_unbind_that_leaves_the_driver_is_refused_naming_it() {
    let (code, stdout, stderr, _) = act(unbind_leaves_the_driver, "json", &["unbind", "dpsw.0"]);
    assert_eq!((code, stderr.as_str()), (Exit::Refused, ""));
    let refused = json(&stdout);
    assert_eq!(refused["errors"][0]["code"], "E0419");
    assert_eq!(refused["standing"]["driver"], driver().as_str());
    snapshot!("unbind__still_bound_json", stdout);
    let (code, stdout, stderr, _) = act(unbind_leaves_the_driver, "table", &["unbind", "dpsw.0"]);
    assert_eq!((code, stdout.as_str()), (Exit::Refused, ""));
    snapshot!("unbind__still_bound_table", stderr);
}

#[test]
fn show_of_a_bound_switch_names_its_driver() {
    let (code, stdout, stderr, _) = act(bound, "table", &["show", "dpsw.0"]);
    assert_eq!((code, stderr.as_str()), (Exit::Done, ""));
    assert!(
        stdout.contains("\nplugged: no\ndriver: fsl_dpaa2_switch\n"),
        "{stdout}"
    );
    let (code, stdout, _, _) = act(bound, "json", &["show", "dpsw.0"]);
    assert_eq!(code, Exit::Done);
    assert_eq!(json(&stdout)["driver"], driver().as_str());
}
