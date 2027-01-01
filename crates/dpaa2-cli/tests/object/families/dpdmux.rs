//! `object dpdmux show` on a fake board with a full-info demux, a demux on a board whose
//! firmware gates the table sizes, a demux a child container holds and one whose read fails
//! (nested-cli task 5.7), and the verbs that create, destroy, label, connect, disconnect and
//! unbind demuxes on a board the test keeps (object-mutations task 3.4).

use std::collections::BTreeMap;

use dpaa2_api::contract::fake::FakeBackend;
use dpaa2_api::contract::{DpdmuxDetail, DpdmuxIfDetail, DpswIfFace, McControl};
use dpaa2_api::core::family::Family;
use dpaa2_api::core::model::{DpniId, DprcId, ObjectRef};
use dpaa2_api::core::types::ConstructName;
use dpaa2_api::families::dpdmux::{DpdmuxOpt, KERNEL_CFG, Method, ObservedOpts, RawEscape};
use dpaa2_api::families::dpni::DpniCfg;
use dpaa2_api::families::dprc::{ContainerState, Options};
use dpaa2_api::families::dpsw::{CounterReadout, DpswCounterRead, IfLinkState};
use dpaa2_api::families::pool_lifecycle::{ObservedPoolObject, RawDriver, RawLabel};
use dpaa2_api::intent::compiled::Container;
use dpaa2_api::plan::dprc::ObservedContainer;
use dpaa2_cli::error::exit::Exit;
use dpaa2_tools::orchestration::mutation::families::dpdmux::{DemuxCreate, DownlinkCount};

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

/// The 12 counter names `restool dpdmux info` prints, in its order.
const COUNTERS: [&str; 12] = [
    "ingress_all_frames",
    "ingress_all_bytes",
    "ingress_filtered_frames",
    "ingress_discarded_frames",
    "ingress_multicast_frames",
    "ingress_multicast_bytes",
    "ingress_broadcast_frames",
    "ingress_broadcast_bytes",
    "egress_all_frames",
    "egress_all_bytes",
    "egress_discarded_frames",
    "ingress_nobuffer_discards",
];

/// The first `known` counters read `value`; the rest are unread.
fn counters(known: usize, value: u64) -> CounterReadout {
    CounterReadout::new(
        COUNTERS
            .iter()
            .enumerate()
            .map(|(place, &counter)| {
                let read = if place < known {
                    DpswCounterRead::Known(value)
                } else {
                    DpswCounterRead::Unread
                };
                (counter.to_owned(), read)
            })
            .collect(),
    )
}

fn interface(face: DpswIfFace, link: IfLinkState, counters: CounterReadout) -> DpdmuxIfDetail {
    DpdmuxIfDetail {
        face,
        link: Some(link),
        max_frame_length: Some(1536),
        counters,
    }
}

fn row(id: u32, label: &str) -> ObservedPoolObject {
    ObservedPoolObject {
        object: ObjectRef::new(Family::Dpdmux, id),
        label: RawLabel::from(label),
        plugged: false,
        drawn: false,
    }
}

fn dpdmux(id: u32) -> ObjectRef {
    ObjectRef::new(Family::Dpdmux, id)
}

/// A demux on firmware that gates the table sizes: they are absent, the options are an empty
/// set, the uplink faces dpmac.4 with link down, interface 1 is disconnected and every
/// counter reads 0.
fn gated() -> DpdmuxDetail {
    DpdmuxDetail {
        id: Some(0),
        plugged: Some(false),
        options: Some(ObservedOpts::empty()),
        method: Some(Method::CVlanMac),
        manip: Some("DPDMUX_MANIP_NONE".to_owned()),
        num_ifs: Some(1),
        default_if: Some(0),
        mem_size: Some(1024),
        max_dmat_entries: None,
        max_mc_groups: None,
        max_vlan_ids: None,
        custom_key_size: None,
        ifaces: BTreeMap::from([
            (
                0,
                interface(
                    DpswIfFace::Connected(ObjectRef::new(Family::Dpmac, 4)),
                    IfLinkState::Down,
                    counters(12, 0),
                ),
            ),
            (
                1,
                interface(
                    DpswIfFace::Disconnected,
                    IfLinkState::NotApplicable,
                    counters(12, 0),
                ),
            ),
        ]),
    }
}

/// A demux that reads every value: method custom, every table size, a named option beside a
/// raw bit, the uplink on dpmac.4 and interface 1 on dpni.1, whose counter list is cut short.
fn full() -> DpdmuxDetail {
    DpdmuxDetail {
        options: Some(
            ObservedOpts::empty()
                .with_named(DpdmuxOpt::BridgeEn)
                .with_escape(RawEscape::new(0x10)),
        ),
        method: Some(Method::Custom),
        max_dmat_entries: Some(64),
        max_mc_groups: Some(32),
        max_vlan_ids: Some(16),
        custom_key_size: Some(24),
        ifaces: BTreeMap::from([
            (
                0,
                interface(
                    DpswIfFace::Connected(ObjectRef::new(Family::Dpmac, 4)),
                    IfLinkState::Up,
                    counters(12, 7),
                ),
            ),
            (
                1,
                interface(
                    DpswIfFace::Connected(ObjectRef::new(Family::Dpni, 1)),
                    IfLinkState::Up,
                    counters(3, 9),
                ),
            ),
        ]),
        ..gated()
    }
}

/// The root holds the full dpdmux.2, the gated dpdmux.0 and dpdmux.9, whose read fails for
/// want of a detail; the child dprc.2 holds dpdmux.5, labelled.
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
        .with_pool_object(FakeBackend::DEFAULT_ROOT, row(2, ""))
        .with_pool_object(FakeBackend::DEFAULT_ROOT, row(0, ""))
        .with_pool_object(FakeBackend::DEFAULT_ROOT, row(9, ""))
        .with_pool_object(child, row(5, "wan-shared"))
        .with_dpdmux_detail(dpdmux(2), full())
        .with_dpdmux_detail(dpdmux(0), gated())
        .with_dpdmux_detail(dpdmux(5), full())
}

/// Runs `object dpdmux` with `arguments` on the board, in `format`.
fn run(format: &str, arguments: &[&str]) -> (Exit, String, String) {
    let mut command = vec!["dpaa2ctl", "--format", format, "object", "dpdmux"];
    command.extend_from_slice(arguments);
    run_on(&command, BoardOf(board))
}

fn json(stdout: &str) -> serde_json::Value {
    serde_json::from_str(stdout).unwrap()
}

/// The words of the first line of `stdout` that starts with `start`.
fn line<'a>(stdout: &'a str, start: &str) -> Vec<&'a str> {
    stdout
        .lines()
        .find(|line| line.starts_with(start))
        .unwrap_or_else(|| panic!("no line {start}: {stdout}"))
        .split_whitespace()
        .collect()
}

#[test]
fn show_reads_attributes_options_interfaces_and_counters_of_a_full_demux() {
    let (code, stdout, stderr) = run("table", &["show", "dpdmux.2"]);
    assert_eq!((code, stderr.as_str()), (Exit::Done, ""));
    assert!(
        stdout.starts_with(
            "id: dpdmux.2\ncontainer: dprc.1\nlabel: -\nplugged: no\ndriver: -\nmethod: custom\n\
             manip: dpdmux_manip_none\nnum_ifs: 1\ndefault_if: 0\nmem_size: 1024\n\
             max_dmat_entries: 64\nmax_mc_groups: 32\nmax_vlan_ids: 16\ncustom_key_size: 24\n\
             options: bridge_en,0x10\ninterfaces: 2\n"
        ),
        "{stdout}"
    );
    assert_eq!(
        line(&stdout, "  INTERFACE   ENDPOINT"),
        ["INTERFACE", "ENDPOINT", "LINK", "MAX_FRAME_LENGTH"]
    );
    assert_eq!(
        line(&stdout, "  dpdmux.2.0  "),
        ["dpdmux.2.0", "dpmac.4", "up", "1536"]
    );
    assert_eq!(
        line(&stdout, "  dpdmux.2.1  "),
        ["dpdmux.2.1", "dpni.1", "up", "1536"]
    );
    assert!(stdout.contains("\ncounters: 24\n"), "{stdout}");
    for counter in COUNTERS {
        assert_eq!(
            line(&stdout, &format!("  dpdmux.2.0  {counter} ")),
            ["dpdmux.2.0", counter, "7"]
        );
    }
    for (place, counter) in COUNTERS.into_iter().enumerate() {
        let value = if place < 3 { "9" } else { "unknown" };
        assert_eq!(
            line(&stdout, &format!("  dpdmux.2.1  {counter} ")),
            ["dpdmux.2.1", counter, value]
        );
    }
    assert!(!stdout.contains("drawn"), "{stdout}");
    snapshot!("show__table", stdout);
    let (code, stdout, stderr) = run("json", &["show", "dpdmux.2"]);
    assert_eq!((code, stderr.as_str()), (Exit::Done, ""));
    let document = json(&stdout);
    assert_eq!(document["kind"], "dpdmux");
    assert_eq!(document["schema_version"], 1);
    assert_eq!(document["id"], "dpdmux.2");
    assert_eq!(document["method"], "custom");
    assert_eq!(document["custom_key_size"], 24);
    assert_eq!(
        document["options"],
        serde_json::json!(["bridge_en", "0x10"])
    );
    assert_eq!(document["interfaces"][0]["interface"], "dpdmux.2.0");
    assert_eq!(document["interfaces"][0]["connection"], "connected");
    assert_eq!(document["interfaces"][0]["endpoint"], "dpmac.4");
    assert_eq!(document["interfaces"][0]["link"], "up");
    assert_eq!(document["interfaces"][0]["max_frame_length"], 1536);
    assert_eq!(
        document["interfaces"][1]["counters"][2],
        serde_json::json!({"counter": "ingress_filtered_frames", "value": 9})
    );
    assert_eq!(
        document["interfaces"][1]["counters"][3],
        serde_json::json!({"counter": "ingress_discarded_frames", "value": null})
    );
    assert!(document.get("counters").is_none(), "{stdout}");
    assert!(document.get("drawn").is_none(), "{stdout}");
    assert!(document["interfaces"][0].get("counter_rows").is_none());
    snapshot!("show__json", stdout);
}

#[test]
fn show_of_a_demux_with_gated_sizes_reads_unknown_never_zero() {
    let (code, stdout, stderr) = run("table", &["show", "dpdmux.0"]);
    assert_eq!((code, stderr.as_str()), (Exit::Done, ""));
    assert!(stdout.contains("\nmethod: c_vlan_mac\n"), "{stdout}");
    for key in [
        "max_dmat_entries",
        "max_mc_groups",
        "max_vlan_ids",
        "custom_key_size",
    ] {
        assert!(
            stdout.contains(&format!("\n{key}: unknown\n")),
            "{key}: {stdout}"
        );
    }
    assert!(!stdout.contains("max_dmat_entries: 0"), "{stdout}");
    assert!(stdout.contains("\noptions: -\n"), "{stdout}");
    assert_eq!(
        line(&stdout, "  dpdmux.0.0  "),
        ["dpdmux.0.0", "dpmac.4", "down", "1536"]
    );
    assert_eq!(
        line(&stdout, "  dpdmux.0.1  "),
        ["dpdmux.0.1", "-", "n/a", "1536"]
    );
    assert_eq!(
        line(&stdout, "  dpdmux.0.1  ingress_nobuffer_discards"),
        ["dpdmux.0.1", "ingress_nobuffer_discards", "0"]
    );
    let (_, counters) = stdout.split_once("\ncounters: 24\n").unwrap();
    assert!(!counters.contains("unknown"), "{stdout}");
    snapshot!("show__gated_table", stdout);
    let (code, stdout, stderr) = run("json", &["show", "dpdmux.0"]);
    assert_eq!((code, stderr.as_str()), (Exit::Done, ""));
    let document = json(&stdout);
    assert_eq!(document["max_dmat_entries"], serde_json::Value::Null);
    assert_eq!(document["custom_key_size"], serde_json::Value::Null);
    assert_eq!(document["options"], serde_json::json!([]));
    assert_eq!(document["interfaces"][1]["connection"], "disconnected");
    assert_eq!(
        document["interfaces"][1]["endpoint"],
        serde_json::Value::Null
    );
    assert_eq!(document["interfaces"][1]["link"], "n/a");
    assert_eq!(
        document["interfaces"][1]["counters"][0],
        serde_json::json!({"counter": "ingress_all_frames", "value": 0})
    );
    snapshot!("show__gated_json", stdout);
}

#[test]
fn show_of_a_demux_a_child_holds_reads_from_that_container() {
    let (code, stdout, stderr) = run("table", &["show", "dpdmux.5"]);
    assert_eq!((code, stderr.as_str()), (Exit::Done, ""));
    assert!(
        stdout.starts_with(
            "id: dpdmux.5\ncontainer: dprc.2\nlabel: wan-shared\nplugged: no\ndriver: -\n\
             method: custom\n"
        ),
        "{stdout}"
    );
    assert_eq!(
        line(&stdout, "  dpdmux.5.0  "),
        ["dpdmux.5.0", "dpmac.4", "up", "1536"]
    );
}

#[test]
fn a_failing_demux_read_is_a_coded_failure() {
    let (code, stdout, stderr) = run("table", &["show", "dpdmux.9"]);
    assert_eq!((code, stdout.as_str()), (Exit::Refused, ""));
    assert_eq!(
        stderr,
        "error[E0003]: backend-failure: the command failed: fake: no dpdmux dpdmux.9\n"
    );
    let (code, stdout, stderr) = run("json", &["show", "dpdmux.9"]);
    assert_eq!((code, stderr.as_str()), (Exit::Refused, ""));
    let document = json(&stdout);
    assert_eq!(document["kind"], "error");
    assert_eq!(document["errors"][0]["code"], "E0003");
}

#[test]
fn show_of_an_absent_dpdmux_is_a_coded_refusal() {
    let (code, stdout, stderr) = run("table", &["show", "dpdmux.4"]);
    assert_eq!((code, stdout.as_str()), (Exit::Refused, ""));
    assert_eq!(
        stderr,
        "error[E0415]: object-not-found: dpdmux.4 is not held by dprc.1\n  object: dpdmux.4\n"
    );
    snapshot!("show__absent_table", stderr);
    let (code, stdout, stderr) = run("json", &["show", "dpdmux.4"]);
    assert_eq!((code, stderr.as_str()), (Exit::Refused, ""));
    assert_eq!(json(&stdout)["errors"][0]["name"], "object-not-found");
    snapshot!("show__absent_json", stdout);
}

#[test]
fn show_takes_only_a_dpdmux() {
    for arguments in [
        &["show", "dpsw.2"][..],
        &["show", "dpdmux.2", "--container", "dprc.2"],
    ] {
        let (code, stdout, _) = run("table", arguments);
        assert_eq!((code, stdout.as_str()), (Exit::Usage, ""), "{arguments:?}");
    }
}

/// Runs `object dpdmux` with `arguments`, in `format`, on a fresh board `fresh` builds and the
/// test keeps: the exit, stdout, stderr and the board as the run left it.
fn act(
    fresh: fn() -> FakeBackend,
    format: &str,
    arguments: &[&str],
) -> (Exit, String, String, Kept) {
    let board = Kept::new(fresh());
    let mut command = vec!["dpaa2ctl", "--format", format, "object", "dpdmux"];
    command.extend_from_slice(arguments);
    let (code, stdout, stderr) = run_on(&command, board.clone());
    (code, stdout, stderr, board)
}

/// Runs a verb that must be refused as a usage error before any board is asked for: its stderr.
fn usage_error(arguments: &[&str]) -> String {
    let mut command = vec!["dpaa2ctl", "object", "dpdmux"];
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

#[test]
fn a_create_with_only_the_method_and_the_downlink_count_takes_the_engine_values() {
    let arguments = [
        "create",
        "--label",
        "mux0",
        "--method",
        "mac",
        "--num-ifs",
        "2",
    ];
    let (code, stdout, stderr, kept) = act(FakeBackend::new, "json", &arguments);
    assert_eq!((code, stderr.as_str()), (Exit::Done, ""));
    let created = json(&stdout);
    assert_eq!(created["id"], "dpdmux.0");
    assert_eq!(created["label"], "mux0");
    assert_eq!(created["plugged"], false);
    assert_eq!(created["driver"], serde_json::Value::Null);
    assert_eq!(created["method"], "mac");
    assert_eq!(created["num_ifs"], 2);
    assert_eq!(created["default_if"], KERNEL_CFG.default_if);
    assert_eq!(created["max_dmat_entries"], KERNEL_CFG.max_dmat_entries);
    assert_eq!(created["max_mc_groups"], KERNEL_CFG.max_mc_groups);
    let interfaces: Vec<&serde_json::Value> = created["interfaces"]
        .as_array()
        .unwrap()
        .iter()
        .map(|interface| &interface["interface"])
        .collect();
    assert_eq!(interfaces, ["dpdmux.0.0", "dpdmux.0.1", "dpdmux.0.2"]);
    let row = listed(&kept, "dpdmux.0").expect("the root lists the demux");
    assert_eq!((row.label.as_str(), row.plugged), ("mux0", false));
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
        "mux0",
        "--method",
        "c-vlan-mac",
        "--num-ifs",
        "3",
        "--default-if",
        "3",
        "--max-dmat-entries",
        "128",
        "--max-mc-groups",
        "16",
    ];
    let (code, stdout, stderr, _) = act(FakeBackend::new, "json", &arguments);
    assert_eq!((code, stderr.as_str()), (Exit::Done, ""));
    let created = json(&stdout);
    assert_eq!(created["method"], "c_vlan_mac");
    assert_eq!(created["num_ifs"], 3);
    assert_eq!(created["default_if"], 3);
    assert_eq!(created["max_dmat_entries"], 128);
    assert_eq!(created["max_mc_groups"], 16);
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
fn a_create_without_its_method_is_a_usage_error() {
    let stderr = refused(&["create", "--label", "mux0", "--num-ifs", "2"]);
    assert!(stderr.contains("--method"), "{stderr}");
}

#[test]
fn a_downlink_count_out_of_range_is_a_usage_error() {
    let words = [
        "create",
        "--label",
        "mux0",
        "--method",
        "mac",
        "--num-ifs",
        "0",
    ];
    let stderr = refused(&words);
    let sentence = format!("0 is outside 1 to {}", DownlinkCount::HI);
    assert!(stderr.contains(&sentence), "{stderr}");
}

// The check runs once each value is parsed, so its usage line names the whole command.
#[test]
fn a_default_interface_above_the_downlink_count_is_a_usage_error() {
    let words = [
        "create",
        "--label",
        "mux0",
        "--method",
        "mac",
        "--num-ifs",
        "2",
        "--default-if",
        "3",
    ];
    let stderr = refused(&words);
    assert!(
        stderr.starts_with(
            "error: --default-if says 3 and --num-ifs says 2; the default interface is 0 or one \
             of the downlinks\n"
        ),
        "{stderr}"
    );
    assert!(
        stderr.contains("Usage: dpaa2ctl object dpdmux create "),
        "{stderr}"
    );
    snapshot!("create__default_table", stderr);
}

/// An empty board with dpdmux.0, labelled mux0, of two downlinks, made by the board's own
/// create in the root and left unplugged, and dpni.1, labelled eth0, likewise unplugged.
fn demux() -> FakeBackend {
    let board = FakeBackend::new();
    let values = DemuxCreate {
        method: Method::Mac,
        num_ifs: DownlinkCount::new(2).unwrap(),
        default_if: None,
        max_dmat_entries: None,
        max_mc_groups: None,
    };
    let created = board
        .create_dpdmux_in(
            None,
            &values.configuration().unwrap(),
            &ConstructName::from("mux0"),
        )
        .unwrap();
    assert_eq!(created, dpdmux(0));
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

/// The driver the kernel binds a demux to.
fn driver() -> RawDriver {
    RawDriver::from("dpaa2_evb")
}

/// The demux board, its dpdmux.0 bound to the kernel driver.
fn bound() -> FakeBackend {
    demux().with_bound_object(dpdmux(0), driver())
}

#[test]
fn a_destroy_unlists_the_demux() {
    let (code, stdout, stderr, kept) = act(demux, "json", &["destroy", "dpdmux.0"]);
    assert_eq!((code, stderr.as_str()), (Exit::Done, ""));
    let destroyed = json(&stdout);
    assert_eq!(destroyed["kind"], "object_presence");
    assert_eq!(destroyed["listed"], false);
    assert_eq!(listed(&kept, "dpdmux.0"), None);
    snapshot!("destroy__json", stdout);
    let (code, stdout, _, _) = act(demux, "table", &["destroy", "dpdmux.0"]);
    assert_eq!(code, Exit::Done);
    snapshot!("destroy__table", stdout);
}

#[test]
fn a_destroy_of_a_bound_demux_is_refused_naming_the_destroy() {
    let (code, stdout, stderr, kept) = act(bound, "json", &["destroy", "dpdmux.0"]);
    assert_eq!((code, stderr.as_str()), (Exit::Refused, ""));
    let refused = json(&stdout);
    assert_eq!(refused["errors"][0]["act"]["action"], "destroy");
    assert!(listed(&kept, "dpdmux.0").is_some());
    snapshot!("destroy__bound_json", stdout);
    let (code, stdout, stderr, _) = act(bound, "table", &["destroy", "dpdmux.0"]);
    assert_eq!((code, stdout.as_str()), (Exit::Refused, ""));
    snapshot!("destroy__bound_table", stderr);
}

#[test]
fn a_config_sets_the_label_and_reads_it_back() {
    let arguments = ["config", "dpdmux.0", "--label", "mux1"];
    let (code, stdout, stderr, kept) = act(demux, "json", &arguments);
    assert_eq!((code, stderr.as_str()), (Exit::Done, ""));
    assert_eq!(json(&stdout)["label"], "mux1");
    assert_eq!(listed(&kept, "dpdmux.0").unwrap().label.as_str(), "mux1");
    snapshot!("config__json", stdout);
    let (code, stdout, _, _) = act(demux, "table", &arguments);
    assert_eq!(code, Exit::Done);
    snapshot!("config__table", stdout);
}

/// Whether the root lists `object` plugged on the kept board.
fn plugged(kept: &Kept, object: &str) -> bool {
    listed(kept, object).unwrap().plugged
}

#[test]
fn a_connect_of_the_uplink_to_a_port_shows_it_facing_the_port() {
    let arguments = ["connect", "dpdmux.0.0", "dpmac.7"];
    let (code, stdout, stderr, kept) = act(demux, "json", &arguments);
    assert_eq!((code, stderr.as_str()), (Exit::Done, ""));
    let connected = json(&stdout);
    assert_eq!(connected["id"], "dpdmux.0");
    assert_eq!(connected["interfaces"][0]["interface"], "dpdmux.0.0");
    assert_eq!(connected["interfaces"][0]["connection"], "connected");
    assert_eq!(connected["interfaces"][0]["endpoint"], "dpmac.7");
    assert!(!plugged(&kept, "dpdmux.0"));
    snapshot!("connect__json", stdout);
    let (code, stdout, _, _) = act(demux, "table", &arguments);
    assert_eq!(code, Exit::Done);
    snapshot!("connect__table", stdout);
}

#[test]
fn a_connect_of_a_downlink_plugs_the_network_interface_first() {
    let arguments = ["connect", "dpdmux.0.1", "dpni.1"];
    let (code, stdout, stderr, kept) = act(demux, "json", &arguments);
    assert_eq!((code, stderr.as_str()), (Exit::Done, ""));
    let connected = json(&stdout);
    assert_eq!(connected["interfaces"][1]["endpoint"], "dpni.1");
    assert_eq!(
        connected["interfaces"][0]["endpoint"],
        serde_json::Value::Null
    );
    assert!(plugged(&kept, "dpni.1"));
    assert!(!plugged(&kept, "dpdmux.0"));
    snapshot!("connect__downlink_json", stdout);
}

#[test]
fn a_connect_without_the_plug_leaves_the_network_interface_unplugged() {
    let arguments = ["connect", "dpdmux.0.2", "dpni.1", "--plug", "false"];
    let (code, stdout, stderr, kept) = act(demux, "json", &arguments);
    assert_eq!((code, stderr.as_str()), (Exit::Done, ""));
    assert_eq!(json(&stdout)["interfaces"][2]["endpoint"], "dpni.1");
    assert!(!plugged(&kept, "dpni.1"));
}

#[test]
fn a_pair_the_demux_cannot_take_is_a_usage_error_that_sends_nothing() {
    for (arguments, asked) in [
        (["connect", "dpdmux.0.0", "dpni.1"], "dpdmux.0.0 and dpni.1"),
        (
            ["connect", "dpdmux.0.1", "dpmac.7"],
            "dpdmux.0.1 and dpmac.7",
        ),
    ] {
        let (code, stdout, stderr, kept) = act(demux, "table", &arguments);
        assert_eq!((code, stdout.as_str()), (Exit::Usage, ""), "{stderr}");
        assert!(
            stderr.starts_with(&format!(
                "error: interface 0 of a demux takes only a dpmac and the others only a dpni; \
                 asked for: {asked}\n"
            )),
            "{stderr}"
        );
        assert_eq!(kept.0.audit(), demux().audit());
        if asked.starts_with("dpdmux.0.0") {
            snapshot!("connect__pair_table", stderr);
        }
    }
}

#[test]
fn a_connect_past_the_last_downlink_is_refused_before_any_act() {
    let arguments = ["connect", "dpdmux.0.3", "dpni.1"];
    let (code, stdout, stderr, kept) = act(demux, "json", &arguments);
    assert_eq!((code, stderr.as_str()), (Exit::Refused, ""));
    assert_eq!(json(&stdout)["errors"][0]["code"], "E0148");
    assert_eq!(kept.0.audit(), demux().audit());
    assert!(!plugged(&kept, "dpni.1"));
    snapshot!("connect__past_the_last_downlink_json", stdout);
    let (code, stdout, stderr, _) = act(demux, "table", &arguments);
    assert_eq!((code, stdout.as_str()), (Exit::Refused, ""));
    assert!(
        stderr.contains(
            "the demux was created with 2 downlinks, numbered from 1 after its uplink, interface \
             0, and that count cannot change; asked for: 3"
        ),
        "{stderr}"
    );
    snapshot!("connect__past_the_last_downlink_table", stderr);
}

/// The demux board, its uplink connected to dpmac.7 and its downlink dpdmux.0.1 to dpni.1.
fn facing() -> FakeBackend {
    let board = demux();
    let port = ObjectRef::new(Family::Dpmac, 7);
    let interface = ObjectRef::new(Family::Dpni, 1);
    board
        .connect_demux_port(FakeBackend::DEFAULT_ROOT, dpdmux(0), 0, port)
        .unwrap();
    board
        .connect_demux_port(FakeBackend::DEFAULT_ROOT, dpdmux(0), 1, interface)
        .unwrap();
    board
}

#[test]
fn a_disconnect_of_the_uplink_shows_it_facing_nothing() {
    let (code, stdout, stderr, _) = act(facing, "json", &["disconnect", "dpdmux.0.0"]);
    assert_eq!((code, stderr.as_str()), (Exit::Done, ""));
    let disconnected = json(&stdout);
    assert_eq!(disconnected["interfaces"][0]["connection"], "disconnected");
    assert_eq!(
        disconnected["interfaces"][0]["endpoint"],
        serde_json::Value::Null
    );
    assert_eq!(disconnected["interfaces"][1]["endpoint"], "dpni.1");
    snapshot!("disconnect__json", stdout);
    let (code, stdout, _, _) = act(facing, "table", &["disconnect", "dpdmux.0.0"]);
    assert_eq!(code, Exit::Done);
    snapshot!("disconnect__table", stdout);
}

#[test]
fn a_disconnect_of_a_downlink_is_refused_before_any_act() {
    let arguments = ["disconnect", "dpdmux.0.1"];
    let (code, stdout, stderr, kept) = act(facing, "json", &arguments);
    assert_eq!((code, stderr.as_str()), (Exit::Refused, ""));
    assert_eq!(json(&stdout)["errors"][0]["code"], "E0427");
    assert_eq!(kept.0.audit(), facing().audit());
    assert_eq!(
        json(&stdout)["standing"]["interfaces"][1]["endpoint"],
        "dpni.1"
    );
    snapshot!("disconnect__downlink_json", stdout);
    let (code, stdout, stderr, _) = act(facing, "table", &arguments);
    assert_eq!((code, stdout.as_str()), (Exit::Refused, ""));
    assert!(
        stderr.contains(
            "dpdmux.0.1 is connected to dpni.1, and the firmware cannot break a connection \
             between a demux and a network interface; destroy dpni.1 or the demux to remove it"
        ),
        "{stderr}"
    );
    snapshot!("disconnect__downlink_table", stderr);
}

/// The demux board, whose demux connect is accepted and not applied.
fn connect_not_taken() -> FakeBackend {
    demux().with_interface_connect_that_does_not_take()
}

/// The facing board, whose uplink disconnect is accepted and not applied.
fn disconnect_not_taken() -> FakeBackend {
    facing().with_interface_disconnect_that_does_not_take()
}

#[test]
fn a_wiring_act_the_board_does_not_show_is_refused_naming_the_demux_interface() {
    for (name, fresh, arguments, code, action) in [
        (
            "connect__not_set_",
            connect_not_taken as fn() -> FakeBackend,
            &["connect", "dpdmux.0.0", "dpmac.7"][..],
            "E0423",
            "connect",
        ),
        (
            "disconnect__not_set_",
            disconnect_not_taken,
            &["disconnect", "dpdmux.0.0"],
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
        assert!(stderr.contains("dpdmux.0.0"), "{name}: {stderr}");
        snapshot!(format!("{name}table"), stderr);
    }
}

#[test]
fn a_connect_names_a_demux_interface_then_a_network_interface_or_a_port() {
    let stderr = usage_error(&["connect", "dpdmux.0", "dpni.1"]);
    assert!(
        stderr.contains("dpdmux.0 names no interface; write a demux interface as dpdmux.N.I"),
        "{stderr}"
    );
    snapshot!("connect__no_interface_table", stderr);
    let stderr = usage_error(&["connect", "dpsw.1.0", "dpmac.7"]);
    assert!(
        stderr.contains("dpsw.1 is a dpsw; write a demux interface as dpdmux.N.I"),
        "{stderr}"
    );
    snapshot!("connect__other_family_table", stderr);
    let stderr = usage_error(&["connect", "dpdmux.0.0", "dpdmux.1"]);
    assert!(
        stderr.contains("dpdmux.1 is a dpdmux; a demux interface connects to a dpni or to a dpmac"),
        "{stderr}"
    );
    let stderr = usage_error(&["disconnect", "dpdmux.0"]);
    assert!(stderr.contains("dpdmux.0 names no interface"), "{stderr}");
}

#[test]
fn an_unbind_takes_the_demux_from_its_driver() {
    let (code, stdout, stderr, _) = act(bound, "json", &["unbind", "dpdmux.0"]);
    assert_eq!((code, stderr.as_str()), (Exit::Done, ""));
    assert_eq!(json(&stdout)["driver"], serde_json::Value::Null);
    snapshot!("unbind__json", stdout);
    let (code, stdout, _, _) = act(bound, "table", &["unbind", "dpdmux.0"]);
    assert_eq!(code, Exit::Done);
    snapshot!("unbind__table", stdout);
}

/// The bound board, whose unbind leaves the driver.
fn unbind_leaves_the_driver() -> FakeBackend {
    bound().with_object_unbind_that_leaves_the_driver()
}

#[test]
fn an_unbind_that_leaves_the_driver_is_refused_naming_it() {
    let (code, stdout, stderr, _) = act(unbind_leaves_the_driver, "json", &["unbind", "dpdmux.0"]);
    assert_eq!((code, stderr.as_str()), (Exit::Refused, ""));
    let refused = json(&stdout);
    assert_eq!(refused["errors"][0]["code"], "E0419");
    assert_eq!(refused["standing"]["driver"], driver().as_str());
    snapshot!("unbind__still_bound_json", stdout);
    let (code, stdout, stderr, _) = act(unbind_leaves_the_driver, "table", &["unbind", "dpdmux.0"]);
    assert_eq!((code, stdout.as_str()), (Exit::Refused, ""));
    snapshot!("unbind__still_bound_table", stderr);
}

#[test]
fn show_of_a_bound_demux_names_its_driver() {
    let (code, stdout, stderr, _) = act(bound, "table", &["show", "dpdmux.0"]);
    assert_eq!((code, stderr.as_str()), (Exit::Done, ""));
    assert!(
        stdout.contains("\nplugged: no\ndriver: dpaa2_evb\n"),
        "{stdout}"
    );
}
