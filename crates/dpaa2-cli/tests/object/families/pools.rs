//! `object <family> show` for the pool families, one loop over the families, on one fake board
//! (nested-cli task 5.4).

use std::collections::BTreeMap;

use dpaa2_api::contract::fake::FakeBackend;
use dpaa2_api::core::family::Family;
use dpaa2_api::core::model::{DprcId, ObjectRef};
use dpaa2_api::families::dprc::{ContainerState, Options};
use dpaa2_api::families::pool_lifecycle::{ObservedPoolObject, RawLabel};
use dpaa2_api::intent::compiled::Container;
use dpaa2_api::plan::dprc::ObservedContainer;
use dpaa2_cli::error::exit::Exit;

use crate::common::{BoardOf, intent_file, run_on};

/// The families whose `show` reads custody.
const POOLS: [Family; 4] = [Family::Dpbp, Family::Dpio, Family::Dpcon, Family::Dpmcp];

/// A configuration file no test writes.
const NO_FILE: &str = "/no/such/directory/topology.toml";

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

/// Of every pool family, the child dprc.2 holds object 3 labelled neta; the root holds object 4
/// unlabelled and unplugged, and object 5 labelled vendor.
fn board() -> FakeBackend {
    let child = DprcId::new(2);
    let mut board = FakeBackend::new().with_container(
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
    );
    for family in POOLS {
        board = board
            .with_pool_object(child, row(family, 3, "neta", true))
            .with_pool_object(DprcId::ROOT, row(family, 4, "", false))
            .with_pool_object(DprcId::ROOT, row(family, 5, "vendor", true));
    }
    board
}

/// A configuration file that declares the name neta.
fn declaring() -> String {
    intent_file("[port.neta]\ndpmac = \"dpmac.7\"\nrate = 10000\n")
}

/// Runs `object <family> show <object>` on the board, in `format`, with `config` as the
/// configuration file.
fn show(format: &str, family: Family, object: &str, config: &str) -> (Exit, String, String) {
    let command = [
        "dpaa2ctl",
        "--format",
        format,
        "--config",
        config,
        "object",
        family.as_str(),
        "show",
        object,
    ];
    run_on(&command, BoardOf(board))
}

fn json(stdout: &str) -> serde_json::Value {
    serde_json::from_str(stdout).unwrap()
}

#[test]
fn show_of_a_declared_label_reads_managed_custody() {
    let config = declaring();
    for family in POOLS {
        let name = family.as_str();
        let object = format!("{name}.3");
        let (code, stdout, stderr) = show("table", family, &object, &config);
        assert_eq!((code, stderr.as_str()), (Exit::Done, ""), "{family}");
        assert_eq!(
            stdout,
            format!(
                "id: {object}\ncontainer: dprc.2\nlabel: neta\nplugged: yes\ncustody: managed\n"
            ),
            "{family}"
        );
        snapshot!(format!("object__{name}__show__table"), stdout);
        let (code, stdout, stderr) = show("json", family, &object, &config);
        assert_eq!((code, stderr.as_str()), (Exit::Done, ""), "{family}");
        assert_eq!(
            json(&stdout),
            serde_json::json!({
                "kind": "pool_object",
                "schema_version": 1,
                "family": name,
                "id": object,
                "container": "dprc.2",
                "label": "neta",
                "plugged": true,
                "custody": "managed",
            }),
            "{family}"
        );
        snapshot!(format!("object__{name}__show__json"), stdout);
    }
}

#[test]
fn show_without_a_configuration_file_reads_unknown_custody() {
    let (code, stdout, stderr) = show("table", Family::Dpbp, "dpbp.3", NO_FILE);
    assert_eq!((code, stderr.as_str()), (Exit::Done, ""));
    assert_eq!(
        stdout,
        "id: dpbp.3\ncontainer: dprc.2\nlabel: neta\nplugged: yes\ncustody: unknown\n"
    );
    snapshot!("object__dpbp__show__unknown_custody_table", stdout);
    let (code, stdout, stderr) = show("json", Family::Dpbp, "dpbp.3", NO_FILE);
    assert_eq!((code, stderr.as_str()), (Exit::Done, ""));
    assert_eq!(json(&stdout)["custody"], serde_json::Value::Null);
    snapshot!("object__dpbp__show__unknown_custody_json", stdout);
}

#[test]
fn show_with_an_invalid_configuration_file_is_a_coded_failure() {
    let invalid = intent_file("[port.neta]\nrate = \"fast\"\n");
    let (code, stdout, stderr) = show("table", Family::Dpbp, "dpbp.3", &invalid);
    assert_eq!((code, stdout.as_str()), (Exit::Refused, ""));
    assert_eq!(
        stderr,
        "error[E0100]: invalid-intent: invalid configuration: invalid type: string \"fast\", \
         expected i64\n"
    );
    let (code, stdout, stderr) = show("json", Family::Dpbp, "dpbp.3", &invalid);
    assert_eq!((code, stderr.as_str()), (Exit::Refused, ""));
    let document = json(&stdout);
    assert_eq!(document["kind"], "error");
    assert_eq!(document["errors"][0]["code"], "E0100");
}

#[test]
fn show_of_an_unlabelled_object_reads_dpl_born_custody() {
    let (code, stdout, stderr) = show("table", Family::Dpbp, "dpbp.4", &declaring());
    assert_eq!((code, stderr.as_str()), (Exit::Done, ""));
    assert_eq!(
        stdout,
        "id: dpbp.4\ncontainer: dprc.1\nlabel: -\nplugged: no\ncustody: dpl-born\n"
    );
    snapshot!("object__dpbp__show__dpl_born_table", stdout);
}

#[test]
fn show_of_an_undeclared_label_reads_foreign_custody() {
    let (code, stdout, stderr) = show("table", Family::Dpbp, "dpbp.5", &declaring());
    assert_eq!((code, stderr.as_str()), (Exit::Done, ""));
    assert_eq!(
        stdout,
        "id: dpbp.5\ncontainer: dprc.1\nlabel: vendor\nplugged: yes\ncustody: foreign\n"
    );
    snapshot!("object__dpbp__show__foreign_table", stdout);
}

#[test]
fn show_of_an_absent_pool_object_is_a_coded_refusal() {
    let (code, stdout, stderr) = show("table", Family::Dpbp, "dpbp.9", NO_FILE);
    assert_eq!((code, stdout.as_str()), (Exit::Refused, ""));
    assert_eq!(
        stderr,
        "error[E0415]: object-not-found: dpbp.9 is not held by dprc.1\n  object: dpbp.9\n"
    );
    snapshot!("object__dpbp__show__absent_table", stderr);
    let (code, stdout, stderr) = show("json", Family::Dpbp, "dpbp.9", NO_FILE);
    assert_eq!((code, stderr.as_str()), (Exit::Refused, ""));
    assert_eq!(json(&stdout)["errors"][0]["name"], "object-not-found");
    snapshot!("object__dpbp__show__absent_json", stdout);
}

#[test]
fn show_takes_only_an_object_of_its_family() {
    let (code, stdout, _) = show("table", Family::Dpbp, "dpio.3", NO_FILE);
    assert_eq!((code, stdout.as_str()), (Exit::Usage, ""));
}
