//! `object dpmac show` on fake boards: a converged kernel port, a driverless port, a demux-fed
//! port and boards whose reads fail (nested-cli task 5.3), and the verb that labels a port on a
//! board the test keeps (object-mutations task 3.5).

use std::collections::BTreeMap;
use std::time::Duration;

use dpaa2_api::contract::fake::FakeBackend;
use dpaa2_api::contract::{DpdmuxDetail, DpdmuxIfDetail, DpswIfFace, McControl};
use dpaa2_api::core::error::Error;
use dpaa2_api::core::family::Family;
use dpaa2_api::core::model::{
    DesiredPort, DesiredTopology, DpmacId, DpniId, DprcId, LinkType, MacAddr, ObjectRef,
};
use dpaa2_api::families::dpmac::{
    CarrierSource, CounterRead, CounterReadout, CounterRow, DPMAC_1039_COUNTER_ROWS,
};
use dpaa2_api::families::dpsw::CounterReadout as DpswCounterReadout;
use dpaa2_api::families::pool_lifecycle::{ObservedPoolObject, RawLabel};
use dpaa2_api::plan::{Class, Transition};
use dpaa2_cli::error::exit::Exit;
use dpaa2_tools::StatusReport;
use dpaa2_tools::orchestration::passes::{self, ConvergeConfig, Outcome};
use dpaa2_tools::orchestration::run::Run;

use crate::common::board::Kept;
use crate::common::{BoardOf, NoBoard, intent_file, run_on};

/// Asserts a snapshot kept beside the other `object` snapshots, named by its command path.
macro_rules! snapshot {
    ($name:expr, $value:expr) => {
        insta::with_settings!({ snapshot_path => "../snapshots" }, {
            insta::assert_snapshot!($name, $value);
        })
    };
}

/// The burned-in MAC of dpmac.7.
const MAC_7: MacAddr = MacAddr::new([2, 0, 0, 0, 0, 7]);
/// The burned-in MAC of dpmac.9.
const MAC_9: MacAddr = MacAddr::new([2, 0, 0, 0, 0, 9]);

/// A configuration file no test writes.
const NO_FILE: &str = "/no/such/directory/topology.toml";

fn row(family: Family, id: u32) -> ObservedPoolObject {
    ObservedPoolObject {
        object: ObjectRef::new(family, id),
        label: RawLabel::from(""),
        plugged: true,
        drawn: false,
    }
}

/// The port the converged board declares on dpmac.7.
fn desired() -> DesiredTopology {
    DesiredTopology::from_ports([DesiredPort::new(DpmacId::new(7), "lan0")])
}

/// A root holding the PHY dpmac.7, converged to a kernel port: its peer dpni.1 inherits its MAC
/// and reads carrier up.
fn converged() -> FakeBackend {
    let backend = FakeBackend::new()
        .with_dpmac(DpmacId::new(7), LinkType::Phy, MAC_7)
        .with_carrier(CarrierSource::PeerDpni(DpniId::new(1)), true)
        .with_pool_object(FakeBackend::DEFAULT_ROOT, row(Family::Dpmac, 7));
    let config = ConvergeConfig {
        deadline: Duration::from_secs(5),
        poll_interval: Duration::ZERO,
        prune: false,
        allow: Class::Disruptive,
    };
    assert_eq!(
        passes::ensure(
            &desired(),
            &Run::new(&backend, &backend, FakeBackend::DEFAULT_ROOT),
            config
        )
        .unwrap(),
        Outcome::Converged
    );
    backend
}

/// The converged board whose counters carry the board's own row names, the pause row at 18.
fn named_counters() -> FakeBackend {
    let backend = converged();
    let mut rows: Vec<(String, CounterRead)> = (0..28u64)
        .map(|i| (format!("row-{i}"), CounterRead::Known(i)))
        .collect();
    rows[18] = ("rx pause".to_owned(), CounterRead::Known(9191));
    backend.set_counters(DpmacId::new(7), CounterReadout::Vocabulary(rows));
    backend
}

/// A row the board printed, valued `value`, marked by whether the firmware lists it.
fn printed(row: &str, value: u64, expected: bool) -> CounterRow {
    CounterRow {
        counter: row.to_owned(),
        value: CounterRead::Known(value),
        expected,
    }
}

/// The converged board printing the 28 rows its firmware lists and two more.
fn version_signal() -> FakeBackend {
    let backend = converged();
    let mut rows: Vec<CounterRow> = (0..28u64)
        .map(|i| printed(&format!("row-{i}"), i, true))
        .collect();
    rows.extend([printed("tx control", 7, false), printed("tx fcs", 3, false)]);
    backend.set_counters(
        DpmacId::new(7),
        CounterReadout::VersionSignal {
            expected: DPMAC_1039_COUNTER_ROWS,
            got: DPMAC_1039_COUNTER_ROWS + 2,
            rows,
        },
    );
    backend
}

/// The converged board printing 27 of the 28 rows its firmware lists: `row-0` does not come.
fn short_counter_rows() -> FakeBackend {
    let backend = converged();
    let mut rows: Vec<CounterRow> = (1..28u64)
        .map(|i| printed(&format!("row-{i}"), i, true))
        .collect();
    rows.push(CounterRow {
        counter: "row-0".to_owned(),
        value: CounterRead::NotRead,
        expected: true,
    });
    backend.set_counters(
        DpmacId::new(7),
        CounterReadout::VersionSignal {
            expected: DPMAC_1039_COUNTER_ROWS,
            got: DPMAC_1039_COUNTER_ROWS - 1,
            rows,
        },
    );
    backend
}

/// The converged board whose topology read fails.
fn unobservable() -> FakeBackend {
    converged().with_observe_refusal(|| Error::Backend("topology unreadable".to_owned()))
}

/// A root holding the fixed-link dpmac.9, with no peer and no interface.
fn driverless() -> FakeBackend {
    FakeBackend::new()
        .with_dpmac(DpmacId::new(9), LinkType::Fixed, MAC_9)
        .with_pool_object(FakeBackend::DEFAULT_ROOT, row(Family::Dpmac, 9))
}

/// A root holding dpmac.9 on the uplink of dpdmux.0, whose evb interface reads carrier up.
fn demux_fed() -> FakeBackend {
    demux_fed_on(FakeBackend::new(), FakeBackend::DEFAULT_ROOT)
}

/// `board`'s root `root` holding dpmac.9 on the uplink of dpdmux.0, as [`demux_fed`] has it.
fn demux_fed_on(board: FakeBackend, root: DprcId) -> FakeBackend {
    let mux = ObjectRef::new(Family::Dpdmux, 0);
    let uplink = DpdmuxIfDetail {
        face: DpswIfFace::Connected(ObjectRef::new(Family::Dpmac, 9)),
        link: None,
        max_frame_length: None,
        counters: DpswCounterReadout::new(vec![]),
    };
    let detail = DpdmuxDetail {
        id: Some(0),
        plugged: Some(true),
        options: None,
        method: None,
        manip: None,
        num_ifs: None,
        default_if: None,
        mem_size: None,
        max_dmat_entries: None,
        max_mc_groups: None,
        max_vlan_ids: None,
        custom_key_size: None,
        ifaces: BTreeMap::from([(0, uplink)]),
    };
    board
        .with_dpmac(DpmacId::new(9), LinkType::Phy, MAC_9)
        .with_carrier(CarrierSource::EvbUplink(mux), true)
        .with_pool_object(root, row(Family::Dpmac, 9))
        .with_pool_object(root, row(Family::Dpdmux, 0))
        .with_dpdmux_detail(mux, detail)
}

/// Runs `object dpmac show` of `object` on `board`, in `format`, with `config` as the
/// configuration file.
fn show(
    board: fn() -> FakeBackend,
    format: &str,
    object: &str,
    config: &str,
) -> (Exit, String, String) {
    let command = [
        "dpaa2ctl", "--format", format, "--config", config, "object", "dpmac", "show", object,
    ];
    run_on(&command, BoardOf(board))
}

fn json(stdout: &str) -> serde_json::Value {
    serde_json::from_str(stdout).unwrap()
}

#[test]
fn show_of_a_converged_kernel_port_reads_its_full_surface() {
    let (code, stdout, stderr) = show(converged, "table", "dpmac.7", NO_FILE);
    assert_eq!((code, stderr.as_str()), (Exit::Done, ""));
    assert!(
        stdout.starts_with(&format!(
            "id: dpmac.7\nlabel: -\nlink_type: phy\neth_if: other_serdes_protocol\n\
             max_rate: 10000\nmac: {MAC_7}\narbitration: kernel-owned\npeer: dpni.1\n\
             mac_relation: inherited\ncarrier: up\ncounter_rows:\n  read: 28\n  expected: 28\n\
             counters: 28\n  COUNTER     VALUE\n  counter-0   0\n"
        )),
        "{stdout}"
    );
    snapshot!("show__table", stdout);
    let (code, stdout, _) = show(converged, "json", "dpmac.7", NO_FILE);
    assert_eq!(code, Exit::Done);
    let document = json(&stdout);
    assert_eq!(document["kind"], "dpmac");
    assert_eq!(document["family"], "dpmac");
    assert_eq!(document["id"], "dpmac.7");
    assert_eq!(document["peer"], "dpni.1");
    assert_eq!(document["counters"].as_array().unwrap().len(), 28);
    assert_eq!(
        document["counters"][0],
        serde_json::json!({"counter": "counter-0", "value": 0})
    );
    snapshot!("show__json", stdout);
}

#[test]
fn a_shown_value_never_reaches_the_plan() {
    for board in [converged, named_counters] {
        let (code, _, _) = show(board, "table", "dpmac.7", NO_FILE);
        assert_eq!(code, Exit::Done);
        let backend = board();
        let observed = passes::observe(&backend, &backend).unwrap();
        let report = StatusReport::compute(&desired(), &observed);
        assert_eq!(report.plan.transitions, [] as [Transition; 0]);
        assert!(!report.has_diverged());
    }
}

#[test]
fn counters_read_under_their_carried_names() {
    let (code, stdout, _) = show(named_counters, "table", "dpmac.7", NO_FILE);
    assert_eq!(code, Exit::Done);
    assert!(stdout.contains("\n  rx pause  9191\n"), "{stdout}");
    assert!(!stdout.contains("IngressPauseFrames"), "{stdout}");
    let (_, stdout, _) = show(named_counters, "json", "dpmac.7", NO_FILE);
    assert_eq!(
        json(&stdout)["counters"][18],
        serde_json::json!({"counter": "rx pause", "value": 9191})
    );
}

#[test]
fn show_of_a_driverless_port_reads_offered_and_the_driverless_carrier() {
    let (code, stdout, stderr) = show(driverless, "table", "dpmac.9", NO_FILE);
    assert_eq!((code, stderr.as_str()), (Exit::Done, ""));
    assert!(
        stdout.contains(&format!(
            "\nlink_type: fixed\neth_if: other_serdes_protocol\nmax_rate: 10000\n\
             mac: {MAC_9}\narbitration: offered\npeer: -\nmac_relation: pending\n\
             carrier: driverless\n"
        )),
        "{stdout}"
    );
}

#[test]
fn show_of_a_demux_fed_port_names_the_demux_and_no_mac_relation() {
    let (code, stdout, stderr) = show(demux_fed, "table", "dpmac.9", NO_FILE);
    assert_eq!((code, stderr.as_str()), (Exit::Done, ""));
    assert!(
        stdout.contains(
            "\narbitration: remote-owned\npeer: dpdmux.0\nmac_relation: -\ncarrier: up\n"
        ),
        "{stdout}"
    );
    snapshot!("show__demux_fed_table", stdout);
    let (code, stdout, _) = show(demux_fed, "json", "dpmac.9", NO_FILE);
    assert_eq!(code, Exit::Done);
    let document = json(&stdout);
    assert_eq!(document["peer"], "dpdmux.0");
    assert_eq!(document["mac_relation"], serde_json::Value::Null);
    snapshot!("show__demux_fed_json", stdout);
}

#[test]
fn a_counter_row_mismatch_lists_every_row_read_marked_by_the_expected_list() {
    let (code, stdout, stderr) = show(version_signal, "table", "dpmac.7", NO_FILE);
    assert_eq!((code, stderr.as_str()), (Exit::Done, ""));
    assert!(
        stdout.contains("counter_rows:\n  read: 30\n  expected: 28\ncounters: 30\n"),
        "{stdout}"
    );
    let rows: Vec<Vec<&str>> = stdout
        .lines()
        .skip_while(|line| !line.starts_with("counters:"))
        .skip(1)
        .map(|line| line.split_whitespace().collect())
        .collect();
    assert_eq!(rows[0], ["COUNTER", "VALUE", "EXPECTED"]);
    assert_eq!(
        rows[1..]
            .iter()
            .filter(|row| row.last() == Some(&"yes"))
            .count(),
        28
    );
    assert_eq!(
        rows[1..]
            .iter()
            .filter(|row| row.last() == Some(&"no"))
            .count(),
        2
    );
    assert_eq!(rows[30], ["tx", "fcs", "3", "no"]);
    snapshot!("show__counter_row_mismatch_table", stdout);
    let (code, stdout, _) = show(version_signal, "json", "dpmac.7", NO_FILE);
    assert_eq!(code, Exit::Done);
    let document = json(&stdout);
    assert_eq!(
        document["counter_rows"],
        serde_json::json!({"read": 30, "expected": 28})
    );
    let counters = document["counters"].as_array().unwrap();
    assert_eq!(counters.len(), 30);
    assert_eq!(
        counters
            .iter()
            .filter(|row| row["expected"] == true)
            .count(),
        28
    );
    assert_eq!(
        counters[28],
        serde_json::json!({"counter": "tx control", "value": 7, "expected": false})
    );
    snapshot!("show__counter_row_mismatch_json", stdout);
}

#[test]
fn an_expected_row_that_did_not_come_reads_unknown_never_zero() {
    let (code, stdout, stderr) = show(short_counter_rows, "table", "dpmac.7", NO_FILE);
    assert_eq!((code, stderr.as_str()), (Exit::Done, ""));
    assert!(
        stdout.contains("counter_rows:\n  read: 27\n  expected: 28\ncounters: 28\n"),
        "{stdout}"
    );
    let last: Vec<&str> = stdout.lines().last().unwrap().split_whitespace().collect();
    assert_eq!(last, ["row-0", "unknown", "yes"]);
    snapshot!("show__counter_row_missing_table", stdout);
    let (code, stdout, _) = show(short_counter_rows, "json", "dpmac.7", NO_FILE);
    assert_eq!(code, Exit::Done);
    assert_eq!(
        json(&stdout)["counters"][27],
        serde_json::json!({"counter": "row-0", "value": null, "expected": true})
    );
    snapshot!("show__counter_row_missing_json", stdout);
}

#[test]
fn the_configuration_file_tells_an_overridden_mac() {
    // The dpni carries the burned-in MAC, so the board alone reads inherited; a file that
    // declares that MAC for the port reads overridden.
    let (_, stdout, _) = show(converged, "table", "dpmac.7", NO_FILE);
    assert!(stdout.contains("\nmac_relation: inherited\n"), "{stdout}");
    let declaring = intent_file(&format!(
        "[port.lan0]\ndpmac = \"dpmac.7\"\nrate = 10000\nmac = \"{MAC_7}\"\n"
    ));
    let (code, stdout, stderr) = show(converged, "table", "dpmac.7", &declaring);
    assert_eq!((code, stderr.as_str()), (Exit::Done, ""));
    assert!(stdout.contains("\nmac_relation: overridden\n"), "{stdout}");
}

#[test]
fn an_invalid_configuration_file_is_a_coded_failure() {
    let invalid = intent_file("[port.lan0]\nrate = \"fast\"\n");
    let (code, stdout, stderr) = show(converged, "table", "dpmac.7", &invalid);
    assert_eq!((code, stdout.as_str()), (Exit::Refused, ""));
    assert_eq!(
        stderr,
        "error[E0100]: invalid-intent: invalid type: string \"fast\", \
         expected i64\n"
    );
    let (code, stdout, stderr) = show(converged, "json", "dpmac.7", &invalid);
    assert_eq!((code, stderr.as_str()), (Exit::Refused, ""));
    let document = json(&stdout);
    assert_eq!(document["kind"], "error");
    assert_eq!(document["errors"][0]["code"], "E0100");
}

#[test]
fn a_failing_topology_read_is_a_coded_failure() {
    let (code, stdout, stderr) = show(unobservable, "table", "dpmac.7", NO_FILE);
    assert_eq!((code, stdout.as_str()), (Exit::Refused, ""));
    assert_eq!(
        stderr,
        "error[E0003]: backend-failure: the command failed: topology unreadable\n"
    );
    let (code, stdout, stderr) = show(unobservable, "json", "dpmac.7", NO_FILE);
    assert_eq!((code, stderr.as_str()), (Exit::Refused, ""));
    let document = json(&stdout);
    assert_eq!(document["kind"], "error");
    assert_eq!(document["errors"][0]["code"], "E0003");
}

#[test]
fn show_of_an_absent_dpmac_is_a_coded_refusal() {
    let (code, stdout, stderr) = show(converged, "table", "dpmac.3", NO_FILE);
    assert_eq!((code, stdout.as_str()), (Exit::Refused, ""));
    assert_eq!(
        stderr,
        "error[E0415]: object-not-found: dpmac.3 is not held by dprc.1\n  object: dpmac.3\n"
    );
    snapshot!("show__absent_table", stderr);
    let (code, stdout, stderr) = show(converged, "json", "dpmac.3", NO_FILE);
    assert_eq!((code, stderr.as_str()), (Exit::Refused, ""));
    assert_eq!(json(&stdout)["errors"][0]["name"], "object-not-found");
    snapshot!("show__absent_json", stdout);
}

#[test]
fn show_takes_only_a_dpmac() {
    for object in ["dpni.1", "7"] {
        let (code, stdout, _) = show(converged, "table", object, NO_FILE);
        assert_eq!((code, stdout.as_str()), (Exit::Usage, ""), "{object}");
    }
}

/// Runs `object dpmac` with `arguments`, in `format`, on the driverless board the test keeps:
/// the exit, stdout, stderr and the board as the run left it.
fn act(format: &str, arguments: &[&str]) -> (Exit, String, String, Kept) {
    let board = Kept::new(driverless());
    let mut command = vec!["dpaa2ctl", "--format", format, "object", "dpmac"];
    command.extend_from_slice(arguments);
    let (code, stdout, stderr) = run_on(&command, board.clone());
    (code, stdout, stderr, board)
}

#[test]
fn a_config_sets_the_label_and_reads_it_back() {
    let arguments = ["config", "dpmac.9", "--label", "wan0"];
    let (code, stdout, stderr, kept) = act("json", &arguments);
    assert_eq!((code, stderr.as_str()), (Exit::Done, ""));
    assert_eq!(json(&stdout)["label"], "wan0");
    let row = kept
        .0
        .observe_objects(None)
        .unwrap()
        .into_iter()
        .find(|row| row.object == ObjectRef::new(Family::Dpmac, 9))
        .unwrap();
    assert_eq!(row.label.as_str(), "wan0");
    snapshot!("config__json", stdout);
    let (code, stdout, _, _) = act("table", &arguments);
    assert_eq!(code, Exit::Done);
    snapshot!("config__table", stdout);
}

#[test]
fn a_config_of_an_absent_dpmac_is_refused_before_any_act() {
    let arguments = ["config", "dpmac.3", "--label", "wan0"];
    let (code, stdout, stderr, kept) = act("json", &arguments);
    assert_eq!((code, stderr.as_str()), (Exit::Refused, ""));
    assert_eq!(json(&stdout)["errors"][0]["code"], "E0415");
    assert_eq!(kept.0.audit(), Vec::<String>::new());
    snapshot!("config__absent_json", stdout);
    let (code, stdout, stderr, _) = act("table", &arguments);
    assert_eq!((code, stdout.as_str()), (Exit::Refused, ""));
    snapshot!("config__absent_table", stderr);
}

// A port is born with the board: its verbs read and label it, and never create or destroy it.
#[test]
fn the_help_names_no_create_and_no_destroy() {
    let (code, stdout, _) = run_on(&["dpaa2ctl", "object", "dpmac", "--help"], NoBoard);
    assert_eq!(code, Exit::Done);
    for verb in ["list", "show", "config"] {
        assert!(stdout.contains(&format!("\n  {verb} ")), "{stdout}");
    }
    for verb in ["create", "destroy"] {
        assert!(!stdout.contains(&format!("\n  {verb} ")), "{stdout}");
    }
}

#[test]
fn on_another_root_show_reads_the_demux_uplink_from_that_root() {
    let command = [
        "dpaa2ctl", "--root", "dprc.5", "--format", "json", "--config", NO_FILE, "object", "dpmac",
        "show", "dpmac.9",
    ];
    let board = || demux_fed_on(FakeBackend::new().with_root(DprcId::new(5)), DprcId::new(5));
    let (code, stdout, stderr) = run_on(&command, BoardOf(board));
    assert_eq!((code, stderr.as_str()), (Exit::Done, ""));
    let document = json(&stdout);
    assert_eq!(document["peer"], "dpdmux.0");
    assert_eq!(document["mac_relation"], serde_json::Value::Null);
}
