//! `mc capacity` on the fake board (nested-cli task 4.1).

use dpaa2_api::contract::fake::FakeBackend;
use dpaa2_api::core::family::Family;
use dpaa2_api::core::model::ObjectRef;
use dpaa2_api::families::pool_lifecycle::{ObservedPoolObject, RawLabel};
use dpaa2_api::testkit::ref_inventory;
use dpaa2_cli::error::exit::Exit;

use crate::common::{BoardOf, FakeBoard, run_on};

/// The reference inventory over a root holding three dpbp objects.
fn reference() -> FakeBackend {
    let mut board = FakeBackend::new().with_inventory(ref_inventory(8));
    for id in 0..3 {
        let row = ObservedPoolObject {
            object: ObjectRef::new(Family::Dpbp, id),
            label: RawLabel::from(""),
            plugged: true,
            drawn: false,
        };
        board = board.with_pool_object(FakeBackend::DEFAULT_ROOT, row);
    }
    board
}

#[test]
fn mc_capacity_prints_the_library_facts() {
    let (code, stdout, stderr) = run_on(&["dpaa2ctl", "mc", "capacity"], BoardOf(reference));
    assert_eq!(code, Exit::Done);
    assert_eq!(stderr, "");
    insta::assert_snapshot!("table", stdout);
}

#[test]
fn mc_capacity_is_null_where_unmeasured() {
    let (code, stdout, _) = run_on(
        &["dpaa2ctl", "--format", "json", "mc", "capacity"],
        BoardOf(reference),
    );
    assert_eq!(code, Exit::Done);
    let document: serde_json::Value = serde_json::from_str(&stdout).unwrap();
    assert_eq!(document["kind"], "capacity");
    let dpbp = document["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["family"] == "dpbp")
        .unwrap();
    assert_eq!(dpbp["ceiling"], serde_json::Value::Null);
    assert_eq!(dpbp["existing"], 3);
    insta::assert_snapshot!("json", stdout);
}

#[test]
fn a_board_without_ceilings_has_no_rows() {
    let (code, stdout, _) = run_on(&["dpaa2ctl", "mc", "capacity"], FakeBoard);
    assert_eq!(code, Exit::Done);
    assert_eq!(stdout, "FAMILY  CEILING  EXISTING  FREE\n");
    let (_, json, _) = run_on(
        &["dpaa2ctl", "--format", "json", "mc", "capacity"],
        FakeBoard,
    );
    let document: serde_json::Value = serde_json::from_str(&json).unwrap();
    assert_eq!(document["items"], serde_json::json!([]));
}
