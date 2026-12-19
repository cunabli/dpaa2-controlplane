//! `object dpdmux show` on a fake board with a full-info demux, a demux on a board whose
//! firmware gates the table sizes, a demux a child container holds and one whose read fails
//! (nested-cli task 5.7).

use std::collections::BTreeMap;

use dpaa2_api::contract::fake::FakeBackend;
use dpaa2_api::contract::{DpdmuxDetail, DpdmuxIfDetail, DpswIfFace};
use dpaa2_api::core::family::Family;
use dpaa2_api::core::model::{DprcId, ObjectRef};
use dpaa2_api::families::dpdmux::{DpdmuxOpt, Method, ObservedOpts, RawEscape};
use dpaa2_api::families::dprc::{ContainerState, Options};
use dpaa2_api::families::dpsw::{CounterReadout, DpswCounterRead, IfLinkState};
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
        .with_pool_object(DprcId::ROOT, row(2, ""))
        .with_pool_object(DprcId::ROOT, row(0, ""))
        .with_pool_object(DprcId::ROOT, row(9, ""))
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
            "id: dpdmux.2\ncontainer: dprc.1\nlabel: -\nplugged: no\nmethod: custom\n\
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
            "id: dpdmux.5\ncontainer: dprc.2\nlabel: wan-shared\nplugged: no\nmethod: custom\n"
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
