//! `object dpseci show` on a fake board with a crypto interface read in full and one whose read
//! the board refuses (nested-cli task 5.5).

use std::collections::BTreeMap;

use dpaa2_api::contract::fake::FakeBackend;
use dpaa2_api::contract::{DpseciDetail, DpseciPortalReadout};
use dpaa2_api::core::family::Family;
use dpaa2_api::core::model::{DprcId, ObjectRef};
use dpaa2_api::families::dprc::{ContainerState, Options};
use dpaa2_api::families::dpseci::{DpseciOpt, OptionMask, RawEscape};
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

/// Why the board refuses the read of dpseci.1, as the library words it.
const REASON: &str =
    "dpseci MC-portal unavailable (open /dev/dprc.1): Permission denied (os error 13)";

fn row(id: u32, label: &str) -> ObservedPoolObject {
    ObservedPoolObject {
        object: ObjectRef::new(Family::Dpseci, id),
        label: RawLabel::from(label),
        plugged: true,
        drawn: false,
    }
}

/// The child dprc.2 holds dpseci.0, unlabelled, read in full with a named option and a raw bit;
/// the root holds dpseci.1, whose read through the container's device the board refuses.
fn board() -> FakeBackend {
    let child = DprcId::new(2);
    let observed = DpseciDetail {
        num_tx_queues: Some(2),
        num_rx_queues: Some(2),
        tx_priorities: vec![1, 2],
        portal: DpseciPortalReadout::Observed {
            options: OptionMask::empty()
                .with_flag(DpseciOpt::HasCg)
                .with_escape(RawEscape::new(0x4)),
            api_major: 5,
            api_minor: 3,
        },
    };
    let refused = DpseciDetail {
        num_tx_queues: Some(2),
        num_rx_queues: Some(2),
        tx_priorities: vec![1, 1],
        portal: DpseciPortalReadout::Unobservable {
            reason: REASON.to_owned(),
        },
    };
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
        .with_pool_object(child, row(0, ""))
        .with_pool_object(DprcId::ROOT, row(1, "crypto0"))
        .with_dpseci_detail(ObjectRef::new(Family::Dpseci, 0), observed)
        .with_dpseci_detail(ObjectRef::new(Family::Dpseci, 1), refused)
}

/// Runs `object dpseci` with `arguments` on the board, in `format`.
fn dpseci(format: &str, arguments: &[&str]) -> (Exit, String, String) {
    let mut command = vec!["dpaa2ctl", "--format", format, "object", "dpseci"];
    command.extend_from_slice(arguments);
    run_on(&command, BoardOf(board))
}

fn json(stdout: &str) -> serde_json::Value {
    serde_json::from_str(stdout).unwrap()
}

#[test]
fn show_reads_queues_priorities_options_with_a_raw_bit_and_the_api_version() {
    let (code, stdout, stderr) = dpseci("table", &["show", "dpseci.0"]);
    assert_eq!((code, stderr.as_str()), (Exit::Done, ""));
    assert_eq!(
        stdout,
        "id: dpseci.0\ncontainer: dprc.2\nlabel: -\nplugged: yes\nnum_tx_queues: 2\n\
         num_rx_queues: 2\ntx_priorities: 1,2\noptions: has_cg,0x4\napi_version: 5.3\n"
    );
    snapshot!("show__table", stdout);
    let (code, stdout, stderr) = dpseci("json", &["show", "dpseci.0"]);
    assert_eq!((code, stderr.as_str()), (Exit::Done, ""));
    assert_eq!(
        json(&stdout),
        serde_json::json!({
            "kind": "dpseci",
            "schema_version": 1,
            "family": "dpseci",
            "id": "dpseci.0",
            "container": "dprc.2",
            "label": null,
            "plugged": true,
            "num_tx_queues": 2,
            "num_rx_queues": 2,
            "tx_priorities": [1, 2],
            "options": ["has_cg", "0x4"],
            "api_version": { "major": 5, "minor": 3 },
        })
    );
    snapshot!("show__json", stdout);
}

#[test]
fn show_of_a_dpseci_whose_read_the_board_refuses_is_a_coded_refusal() {
    let (code, stdout, stderr) = dpseci("table", &["show", "dpseci.1"]);
    assert_eq!((code, stdout.as_str()), (Exit::Refused, ""));
    assert_eq!(
        stderr,
        format!(
            "error[E0416]: board-not-accessible: dpseci.1 could not be read: {REASON}\n  \
             object: dpseci.1\n"
        )
    );
    snapshot!("show__not_accessible_table", stderr);
    let (code, stdout, stderr) = dpseci("json", &["show", "dpseci.1"]);
    assert_eq!((code, stderr.as_str()), (Exit::Refused, ""));
    let document = json(&stdout);
    assert_eq!(document["errors"][0]["name"], "board-not-accessible");
    assert!(stdout.contains(REASON), "{stdout}");
    snapshot!("show__not_accessible_json", stdout);
}

#[test]
fn show_of_an_absent_dpseci_is_a_coded_refusal() {
    let (code, stdout, stderr) = dpseci("table", &["show", "dpseci.9"]);
    assert_eq!((code, stdout.as_str()), (Exit::Refused, ""));
    assert_eq!(
        stderr,
        "error[E0415]: object-not-found: dpseci.9 is not held by dprc.1\n  object: dpseci.9\n"
    );
    snapshot!("show__absent_table", stderr);
    let (code, stdout, stderr) = dpseci("json", &["show", "dpseci.9"]);
    assert_eq!((code, stderr.as_str()), (Exit::Refused, ""));
    assert_eq!(json(&stdout)["errors"][0]["name"], "object-not-found");
    snapshot!("show__absent_json", stdout);
}

#[test]
fn show_takes_only_a_dpseci() {
    let (code, stdout, _) = dpseci("table", &["show", "dpni.0"]);
    assert_eq!((code, stdout.as_str()), (Exit::Usage, ""));
}
