//! `object <family> list` for every family but dprc, on one fake board holding two objects of
//! each family (nested-cli task 5.1).

use dpaa2_api::contract::fake::FakeBackend;
use dpaa2_api::core::family::{ALL_FAMILIES, Family};
use dpaa2_api::core::model::{DprcId, ObjectRef};
use dpaa2_api::families::pool_lifecycle::{ObservedPoolObject, RawLabel};
use dpaa2_cli::error::exit::Exit;

use crate::common::{BoardOf, run_on};

fn row(family: Family, id: u32, label: &str, plugged: bool) -> ObservedPoolObject {
    ObservedPoolObject {
        object: ObjectRef::new(family, id),
        label: RawLabel::from(label),
        plugged,
        drawn: false,
    }
}

/// Every family but dprc, whose list has its own tests.
fn families() -> impl Iterator<Item = Family> {
    ALL_FAMILIES
        .into_iter()
        .filter(|family| *family != Family::Dprc)
}

/// A root holding, of every family, a labelled plugged object 1 and an unlabelled unplugged
/// object 2; the child dprc.2 holds dpni.5 alone.
fn board() -> FakeBackend {
    let mut board = FakeBackend::new();
    for family in families() {
        board = board
            .with_pool_object(FakeBackend::DEFAULT_ROOT, row(family, 1, "lan", true))
            .with_pool_object(FakeBackend::DEFAULT_ROOT, row(family, 2, "", false));
    }
    board.with_pool_object(DprcId::new(2), row(Family::Dpni, 5, "wan", true))
}

/// Runs `object <family> list` with `arguments` on the board, in `format`.
fn list(format: &str, family: Family, arguments: &[&str]) -> (Exit, String, String) {
    let mut command = vec![
        "dpaa2ctl",
        "--format",
        format,
        "object",
        family.as_str(),
        "list",
    ];
    command.extend_from_slice(arguments);
    run_on(&command, BoardOf(board))
}

#[test]
fn list_shows_only_the_objects_of_its_family() {
    for family in families() {
        let (code, stdout, stderr) = list("table", family, &[]);
        assert_eq!((code, stderr.as_str()), (Exit::Done, ""), "{family}");
        let width = format!("{family}.1").len();
        assert_eq!(
            stdout,
            format!(
                "{:width$}  LABEL  PLUGGED\n{family}.1  lan    yes\n{family}.2  -      no\n",
                "OBJECT"
            ),
            "{family}"
        );
        let (code, stdout, stderr) = list("json", family, &[]);
        assert_eq!((code, stderr.as_str()), (Exit::Done, ""), "{family}");
        let document: serde_json::Value = serde_json::from_str(&stdout).unwrap();
        assert_eq!(document["kind"], "object_list", "{family}");
        let name = family.as_str();
        assert_eq!(
            document["items"],
            serde_json::json!([
                {"family": name, "id": format!("{name}.1"), "label": "lan", "plugged": true},
                {"family": name, "id": format!("{name}.2"), "label": null, "plugged": false},
            ]),
            "{family}"
        );
        // Named by command path, as the contract lane requires one JSON snapshot per command.
        insta::with_settings!({
            snapshot_path => "../snapshots",
            prepend_module_to_snapshot => false,
        }, {
            insta::assert_snapshot!(format!("object__{name}__list__json"), stdout);
        });
    }
}

#[test]
fn list_reads_the_container_given() {
    let (code, stdout, stderr) = list("table", Family::Dpni, &["--container", "dprc.2"]);
    assert_eq!((code, stderr.as_str()), (Exit::Done, ""));
    assert_eq!(stdout, "OBJECT  LABEL  PLUGGED\ndpni.5  wan    yes\n");
}
