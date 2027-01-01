//! The changes a plan makes to ports, pools and children, and what it asserts but never writes
//! (nested-cli task 3.2).

use std::collections::BTreeMap;

use dpaa2_api::contract::fake::FakeBackend;
use dpaa2_api::core::family::Family;
use dpaa2_api::core::model::{DpmacId, DpniId, MacAddr, ObjectRef, ObservedDpni};
use dpaa2_api::families::pool_lifecycle::{ObservedPoolObject, RawLabel};

use super::{REFERENCE, document, intent_file, reference, table};

/// The rows of `changes` doing `action` to `object`.
fn rows<'a>(
    document: &'a serde_json::Value,
    action: &str,
    object: &serde_json::Value,
) -> Vec<&'a serde_json::Value> {
    document["changes"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|row| row["action"] == action && &row["object"] == object)
        .collect()
}

#[test]
fn a_port_create_and_connect_carry_their_class_and_the_port() {
    let document = document(reference, REFERENCE, &[]);
    let lan0 = serde_json::json!({ "tenant": null, "family": "dpni", "label": "lan0", "interface": null, "id": null });
    let create = rows(&document, "create", &lan0);
    assert_eq!(create[0]["class"], "disruptive");
    assert_eq!(
        create[0]["from"],
        serde_json::json!({ "kind": "port", "construct": "lan0" })
    );
    let connect = rows(&document, "connect", &lan0);
    assert_eq!(connect[0]["peer"]["id"], "dpmac.4");
}

#[test]
fn a_declared_extra_is_the_last_input() {
    let stdout = table(reference, REFERENCE, &[]);
    assert!(
        stdout.contains("threads=5 (unmeasured),extra=3"),
        "{stdout}"
    );
    let document = document(reference, REFERENCE, &[]);
    let dpio = document["objects"]
        .as_array()
        .unwrap()
        .iter()
        .find(|object| object["tenant"] == "router" && object["family"] == "dpio")
        .unwrap();
    assert_eq!(
        (dpio["requested"].as_i64(), dpio["extra"].as_i64()),
        (Some(10), Some(3))
    );
}

/// The root pools also hold free dpbp objects another construct labelled.
fn strangers() -> FakeBackend {
    (300..302).fold(reference(), |board, ordinal| {
        board.with_pool_object(
            FakeBackend::DEFAULT_ROOT,
            ObservedPoolObject {
                object: ObjectRef::new(Family::Dpbp, ordinal),
                label: RawLabel::from("stranger"),
                plugged: false,
                drawn: false,
            },
        )
    })
}

#[test]
fn undeclared_free_pool_objects_are_destroyed_by_family() {
    let document = document(strangers, REFERENCE, &[]);
    let dpbp = serde_json::json!({ "tenant": null, "family": "dpbp", "label": null, "interface": null, "id": null });
    let pruned = rows(&document, "destroy", &dpbp);
    assert_eq!(pruned.len(), 1, "{document}");
    assert_eq!(pruned[0]["count"], 2);
    assert_eq!(pruned[0]["class"], "disruptive");
    assert!(pruned[0]["from"].is_null());
    let stdout = table(strangers, REFERENCE, &[]);
    assert!(stdout.contains("  disruptive  destroy  dpbp "), "{stdout}");
}

pub const DECLARED: MacAddr = MacAddr::new([0x02, 0, 0, 0, 0, 0x01]);
pub const READ_BACK: MacAddr = MacAddr::new([0x02, 0, 0, 0, 0, 0x02]);

/// lan0 with a MAC the intent asserts.
pub fn asserted() -> String {
    format!(
        "[port.lan0]\ndpmac = \"dpmac.4\"\nrate = 25000\ntenant = \"kernel\"\nmac = \"{DECLARED}\"\n"
    )
}

/// lan0's dpni stands, bound, with another MAC than the one the intent asserts.
pub fn other_mac() -> FakeBackend {
    reference().with_dpni(ObservedDpni {
        id: DpniId::new(1),
        label: Some("lan0".into()),
        connected_to: Some(DpmacId::new(4)),
        mac: Some(READ_BACK),
        netdev: Some("lan0".to_owned()),
        attributes: BTreeMap::new(),
        cfg_observation: None,
    })
}

#[test]
fn an_asserted_mac_that_does_not_hold_is_reported_not_written() {
    let file = intent_file(&asserted());
    let stdout = table(other_mac, &file, &[]);
    let expected = format!(
        "\nassertions: 1\n  PORT  FIELD  ASSERTED           OBSERVED\n  lan0  mac    {DECLARED}  {READ_BACK}\n"
    );
    assert!(stdout.contains(&expected), "{stdout}");
    let document = document(other_mac, &file, &[]);
    assert!(
        document["changes"]
            .as_array()
            .unwrap()
            .iter()
            .all(|row| row["action"] != "config"),
        "{document}"
    );
    assert_eq!(document["assertions"][0]["observed"], READ_BACK.to_string());
    assert!(!table(reference, REFERENCE, &[]).contains("\nassertions:"));
}
