//! `object <family> show` for the families read over the wire: dpci, dpdcei, dpdmai and dprtc,
//! on one fake board (nested-cli task 5.8), and for dpdbg, read from its container's listing
//! (object-mutations task 3.5).

use dpaa2_api::contract::fake::FakeBackend;
use dpaa2_api::core::family::Family;
use dpaa2_api::core::model::ObjectRef;
use dpaa2_api::families::pool_lifecycle::{ObservedPoolObject, RawLabel};
use dpaa2_cli::error::exit::Exit;

use crate::common::{BoardOf, run_on};

/// Asserts a snapshot kept beside the other `object` snapshots, under its full name.
macro_rules! snapshot {
    ($name:expr, $value:expr) => {
        insta::with_settings!({
            snapshot_path => "../snapshots",
            prepend_module_to_snapshot => false,
        }, {
            insta::assert_snapshot!($name, $value);
        })
    };
}

fn row(family: Family, id: u32, label: &str, plugged: bool) -> ObservedPoolObject {
    ObservedPoolObject {
        object: ObjectRef::new(family, id),
        label: RawLabel::from(label),
        plugged,
        drawn: false,
    }
}

/// The root holds the objects the fake reads: dpci.0 peered with dpci.1, dpci.3 with no peer
/// and dpci.5 whose every read is absent, dpdcei.0, dpdmai.0 labelled and plugged, and dprtc.0; it also holds dprtc.1, which the
/// fake cannot read, and dpdbg.0, labelled debug0 and plugged.
fn board() -> FakeBackend {
    [
        row(Family::Dpci, 0, "", false),
        row(Family::Dpci, 3, "", false),
        row(Family::Dpci, 5, "", false),
        row(Family::Dpdcei, 0, "", true),
        row(Family::Dpdmai, 0, "dma0", true),
        row(Family::Dprtc, 0, "", true),
        row(Family::Dprtc, 1, "", true),
        row(Family::Dpdbg, 0, "debug0", true),
    ]
    .into_iter()
    .fold(FakeBackend::new(), |board, object| {
        board.with_pool_object(FakeBackend::DEFAULT_ROOT, object)
    })
}

/// Runs `object <family> show <object>` on the board, in `format`.
fn show(format: &str, family: &str, object: &str) -> (Exit, String, String) {
    let command = [
        "dpaa2ctl", "--format", format, "object", family, "show", object,
    ];
    run_on(&command, BoardOf(board))
}

fn json(stdout: &str) -> serde_json::Value {
    serde_json::from_str(stdout).unwrap()
}

#[test]
fn each_family_shows_what_the_library_reads() {
    let cases = [
        (
            "dpci",
            "dpci.0",
            "id: dpci.0\ncontainer: dprc.1\nlabel: -\nplugged: no\nnum_priorities: 2\n\
             connection: connected\npeer: dpci.1\npeer_num_priorities: 2\nlink: up\n",
            serde_json::json!({
                "kind": "dpci",
                "schema_version": 1,
                "family": "dpci",
                "id": "dpci.0",
                "container": "dprc.1",
                "label": null,
                "plugged": false,
                "num_priorities": 2,
                "connection": "connected",
                "peer": "dpci.1",
                "peer_num_priorities": 2,
                "link": "up",
            }),
        ),
        (
            "dpdcei",
            "dpdcei.0",
            "id: dpdcei.0\ncontainer: dprc.1\nlabel: -\nplugged: yes\nengine: compression\n\
             priority: unknown\n",
            serde_json::json!({
                "kind": "dpdcei",
                "schema_version": 1,
                "family": "dpdcei",
                "id": "dpdcei.0",
                "container": "dprc.1",
                "label": null,
                "plugged": true,
                "engine": "compression",
                "priority": null,
            }),
        ),
        (
            "dpdmai",
            "dpdmai.0",
            "id: dpdmai.0\ncontainer: dprc.1\nlabel: dma0\nplugged: yes\nnum_priorities: 2\n\
             num_queues: 4\noptions: 0x1\npriorities: unknown\n",
            serde_json::json!({
                "kind": "dpdmai",
                "schema_version": 1,
                "family": "dpdmai",
                "id": "dpdmai.0",
                "container": "dprc.1",
                "label": "dma0",
                "plugged": true,
                "num_priorities": 2,
                "num_queues": 4,
                "options": "0x1",
                "priorities": null,
            }),
        ),
        (
            "dpdbg",
            "dpdbg.0",
            "id: dpdbg.0\ncontainer: dprc.1\nlabel: debug0\nplugged: yes\n",
            serde_json::json!({
                "kind": "dpdbg",
                "schema_version": 1,
                "family": "dpdbg",
                "id": "dpdbg.0",
                "container": "dprc.1",
                "label": "debug0",
                "plugged": true,
            }),
        ),
        (
            "dprtc",
            "dprtc.0",
            "id: dprtc.0\ncontainer: dprc.1\nlabel: -\nplugged: yes\ndriver: -\nversion: 2.0\n",
            serde_json::json!({
                "kind": "dprtc",
                "schema_version": 1,
                "family": "dprtc",
                "id": "dprtc.0",
                "container": "dprc.1",
                "label": null,
                "plugged": true,
                "driver": null,
                "version": { "major": 2, "minor": 0 },
            }),
        ),
    ];
    for (family, object, table, document) in cases {
        let (code, stdout, stderr) = show("table", family, object);
        assert_eq!((code, stderr.as_str()), (Exit::Done, ""), "{family}");
        assert_eq!(stdout, table, "{family}");
        snapshot!(format!("object__{family}__show__table"), stdout);
        let (code, stdout, stderr) = show("json", family, object);
        assert_eq!((code, stderr.as_str()), (Exit::Done, ""), "{family}");
        assert_eq!(json(&stdout), document, "{family}");
        snapshot!(format!("object__{family}__show__json"), stdout);
    }
}

#[test]
fn a_dpci_with_no_peer_reads_disconnected_with_nothing_beyond() {
    let (code, stdout, stderr) = show("table", "dpci", "dpci.3");
    assert_eq!((code, stderr.as_str()), (Exit::Done, ""));
    assert_eq!(
        stdout,
        "id: dpci.3\ncontainer: dprc.1\nlabel: -\nplugged: no\nnum_priorities: 1\n\
         connection: disconnected\npeer: -\npeer_num_priorities: -\nlink: down\n"
    );
    snapshot!("object__dpci__show__disconnected_table", stdout);
    let (code, stdout, stderr) = show("json", "dpci", "dpci.3");
    assert_eq!((code, stderr.as_str()), (Exit::Done, ""));
    let document = json(&stdout);
    assert_eq!(document["connection"], "disconnected");
    assert!(document["peer"].is_null() && document["peer_num_priorities"].is_null());
    snapshot!("object__dpci__show__disconnected_json", stdout);
}

#[test]
fn show_of_an_absent_dpdmai_is_a_coded_refusal() {
    let (code, stdout, stderr) = show("table", "dpdmai", "dpdmai.9");
    assert_eq!((code, stdout.as_str()), (Exit::Refused, ""));
    assert_eq!(
        stderr,
        "error[E0415]: object-not-found: dpdmai.9 is not held by dprc.1\n  object: dpdmai.9\n"
    );
    snapshot!("object__dpdmai__show__absent_table", stderr);
    let (code, stdout, stderr) = show("json", "dpdmai", "dpdmai.9");
    assert_eq!((code, stderr.as_str()), (Exit::Refused, ""));
    assert_eq!(json(&stdout)["errors"][0]["code"], "E0415");
    snapshot!("object__dpdmai__show__absent_json", stdout);
}

#[test]
fn show_of_an_absent_dpdbg_is_a_coded_refusal() {
    let (code, stdout, stderr) = show("table", "dpdbg", "dpdbg.9");
    assert_eq!((code, stdout.as_str()), (Exit::Refused, ""));
    assert_eq!(
        stderr,
        "error[E0415]: object-not-found: dpdbg.9 is not held by dprc.1\n  object: dpdbg.9\n"
    );
    snapshot!("object__dpdbg__show__absent_table", stderr);
    let (code, stdout, stderr) = show("json", "dpdbg", "dpdbg.9");
    assert_eq!((code, stderr.as_str()), (Exit::Refused, ""));
    assert_eq!(json(&stdout)["errors"][0]["code"], "E0415");
    snapshot!("object__dpdbg__show__absent_json", stdout);
}

#[test]
fn a_dpci_whose_reads_are_absent_reads_unknown() {
    let (code, stdout, stderr) = show("table", "dpci", "dpci.5");
    assert_eq!((code, stderr.as_str()), (Exit::Done, ""));
    assert_eq!(
        stdout,
        "id: dpci.5\ncontainer: dprc.1\nlabel: -\nplugged: no\nnum_priorities: unknown\n\
         connection: unknown\npeer: unknown\npeer_num_priorities: unknown\nlink: unknown\n"
    );
    snapshot!("object__dpci__show__unknown_table", stdout);
    let (code, stdout, stderr) = show("json", "dpci", "dpci.5");
    assert_eq!((code, stderr.as_str()), (Exit::Done, ""));
    let document = json(&stdout);
    for field in [
        "num_priorities",
        "connection",
        "peer",
        "peer_num_priorities",
        "link",
    ] {
        assert!(document[field].is_null(), "{field}: {stdout}");
    }
    snapshot!("object__dpci__show__unknown_json", stdout);
}

#[test]
fn a_read_the_board_cannot_give_fails_the_show_with_its_code() {
    let (code, stdout, stderr) = show("table", "dprtc", "dprtc.1");
    assert_eq!((code, stdout.as_str()), (Exit::Refused, ""));
    assert!(stderr.starts_with("error[E0005]"), "{stderr}");
    assert!(!stderr.contains("unknown"), "{stderr}");
    snapshot!("object__dprtc__show__read_fails_table", stderr);
    let (code, stdout, stderr) = show("json", "dprtc", "dprtc.1");
    assert_eq!((code, stderr.as_str()), (Exit::Refused, ""));
    assert_eq!(json(&stdout)["errors"][0]["code"], "E0005");
    snapshot!("object__dprtc__show__read_fails_json", stdout);
}
