//! `intent apply` on a fake board both sides share and that outlives a run (nested-cli task 3.3).
//!
//! Every table run here is checked for a Rust debug form and a process reference.

/// Asserts a snapshot kept beside the other `intent` snapshots, named by its module path.
macro_rules! snapshot {
    ($name:expr, $value:expr) => {
        insta::with_settings!({ snapshot_path => "../snapshots" }, {
            insta::assert_snapshot!($name, $value);
        })
    };
}

pub mod board;
mod converged;
mod failures;
mod refusals;

use dpaa2_api::contract::fake::FakeBackend;
use dpaa2_api::core::family::Family;
use dpaa2_api::core::inventory::{Ceiling, Inventory};
use dpaa2_api::core::model::{DpmacId, DprcId, LinkType, MacAddr, ObjectRef};
use dpaa2_api::families::pool_lifecycle::{ObservedPoolObject, RawLabel};
use dpaa2_api::testkit::ref_inventory;
use dpaa2_cli::error::exit::Exit;

use self::board::Kept;
use super::plan::{assert_plain_words, intent_file};
use crate::common::run_on;

/// The dpmacs the test intents name, each a PHY port with its burned-in MAC.
fn with_ports(board: FakeBackend) -> FakeBackend {
    [4, 5, 7, 9].into_iter().fold(board, |board, number| {
        let mac = MacAddr::new([0x02, 0, 0, 0, 0, u8::try_from(number).unwrap()]);
        board.with_dpmac(DpmacId::new(number), LinkType::Phy, mac)
    })
}

/// `count` objects of `family` in the root from `first`, free or drawn by a consumer.
fn seed(board: FakeBackend, family: Family, first: u32, count: u32, drawn: bool) -> FakeBackend {
    (first..first + count).fold(board, |board, ordinal| {
        board.with_pool_object(
            DprcId::ROOT,
            ObservedPoolObject {
                object: ObjectRef::new(family, ordinal),
                label: RawLabel::from(""),
                plugged: drawn,
                drawn,
            },
        )
    })
}

/// A fresh board on `inventory`: the root pools hold what the board's layout leaves free.
fn fresh_on(inventory: Inventory) -> FakeBackend {
    let board = with_ports(FakeBackend::new().with_inventory(inventory));
    let board = seed(board, Family::Dpbp, 0, 16, false);
    let board = seed(board, Family::Dpmcp, 16, 64, false);
    seed(board, Family::Dpcon, 80, 64, false)
}

/// A fresh board with sixteen CPUs and the reference dpmacs.
pub fn fresh() -> FakeBackend {
    fresh_on(ref_inventory(16))
}

/// A board that has run a while: its root pools hold drawn and free objects the tool did not
/// make, enough for the intents here, and its board-wide dpbp pool sits below its ceiling.
pub fn aged() -> FakeBackend {
    let mut inventory = ref_inventory(16);
    inventory
        .ceilings
        .insert(Family::Dpbp, Ceiling::Counted(40));
    let board = with_ports(FakeBackend::new().with_inventory(inventory));
    let board = seed(board, Family::Dpbp, 0, 16, false);
    let board = seed(board, Family::Dpbp, 16, 2, true);
    let board = seed(board, Family::Dpmcp, 18, 64, false);
    let board = seed(board, Family::Dpmcp, 82, 3, true);
    let board = seed(board, Family::Dpcon, 85, 64, false);
    seed(board, Family::Dpcon, 149, 30, true)
}

/// One port the kernel terminates.
pub const ONE_PORT: &str = "[port.lan0]\ndpmac = \"dpmac.4\"\nrate = 25000\ntenant = \"kernel\"\n";

/// The kernel port beside a userspace router on its own port, so the run creates a container.
pub const WITH_ROUTER: &str = "[tenant.router]\ndataplane = \"userspace-poll\"\nmax_cores = 4\n\
    [port.lan0]\ndpmac = \"dpmac.4\"\nrate = 25000\ntenant = \"kernel\"\n\
    [port.wan0]\ndpmac = \"dpmac.7\"\nrate = 10000\ntenant = \"router\"\n";

/// A userspace router on two ports of its own, so its container carries residents.
pub const ROUTER: &str = "[tenant.router]\ndataplane = \"userspace-poll\"\nmax_cores = 16\n\
    [port.wan0]\ndpmac = \"dpmac.7\"\nrate = 10000\ntenant = \"router\"\n\
    [port.wan1]\ndpmac = \"dpmac.9\"\nrate = 10000\ntenant = \"router\"\n";

/// Runs `intent apply` on `board` with `text` as the intent and any further `options`.
pub fn apply(board: &Kept, format: &str, text: &str, options: &[&str]) -> (Exit, String, String) {
    let file = intent_file(text);
    let mut arguments = vec![
        "dpaa2ctl", "--format", format, "intent", "apply", "--intent", &file,
    ];
    arguments.extend_from_slice(options);
    let (code, stdout, stderr) = run_on(&arguments, board.clone());
    if format == "table" {
        assert_plain_words(&stdout);
    }
    (code, stdout, stderr)
}

/// The JSON document a run printed.
pub fn json(text: &str) -> serde_json::Value {
    serde_json::from_str(text).unwrap()
}

#[test]
fn a_converged_run_reports_a_table() {
    let board = Kept::new(fresh());
    let (code, stdout, stderr) = apply(&board, "table", ONE_PORT, &["--allow", "disruptive"]);
    assert_eq!((code, stderr.as_str()), (Exit::Done, ""), "{stderr}");
    assert!(
        stdout.starts_with("apply: converged\nbackend: ledger\n"),
        "{stdout}"
    );
    assert!(
        stdout.contains("\nallow: disruptive\non_failure: rollback\n"),
        "{stdout}"
    );
    snapshot!("table", stdout);
}

#[test]
fn a_converged_run_reports_one_json_document() {
    let board = Kept::new(fresh());
    let (code, stdout, stderr) = apply(&board, "json", ONE_PORT, &["--allow=disruptive"]);
    assert_eq!((code, stderr.as_str()), (Exit::Done, ""), "{stderr}");
    let document = json(&stdout);
    assert_eq!(document["kind"], "convergence");
    assert_eq!(document["schema_version"], 1);
    assert!(document.get("headline").is_none(), "{document}");
    assert_ne!(document["changes"].as_array().unwrap().len(), 0);
    assert_eq!(document["allow"], "disruptive");
    assert_eq!(document["on_failure"], "rollback");
    assert_eq!(document["deadline"], 30);
    snapshot!("json", stdout);
}
