//! `intent plan` on the fake board (nested-cli task 3.2).
//!
//! Every table run here is checked for a Rust debug form and a process reference, and every JSON
//! run for its headline: the worst class the passes judge is the worst class of the rows.

/// Asserts a snapshot kept beside the other `intent` snapshots, named by its module path.
macro_rules! snapshot {
    ($name:expr, $value:expr) => {
        insta::with_settings!({ snapshot_path => "../snapshots" }, {
            insta::assert_snapshot!($name, $value);
        })
    };
}

mod budgets;
mod changes;
mod invocation;
mod objects;
mod refusals;
mod wiring;

use std::collections::BTreeMap;
use std::path::Path;
use std::process;
use std::sync::atomic::{AtomicUsize, Ordering};

use dpaa2_api::contract::fake::FakeBackend;
use dpaa2_api::core::family::Family;
use dpaa2_api::core::inventory::{Ceiling, Inventory};
use dpaa2_api::core::model::{DprcId, ObjectRef};
use dpaa2_api::families::dprc::{ContainerState, Options};
use dpaa2_api::families::pool_lifecycle::{ObservedPoolObject, RawLabel};
use dpaa2_api::intent::compiled::{Container, dprc_default_options};
use dpaa2_api::intent::refuse::Compiled;
use dpaa2_api::plan::Class;
use dpaa2_api::plan::dprc::{ObservedContainer, options_from_permissions};
use dpaa2_api::testkit::ref_inventory;
use dpaa2_cli::error::exit::Exit;
use dpaa2_tools::Gate;
use dpaa2_tools::engine::ConvergeConfig;

use crate::common::{BoardOf, run_on};

pub const REFERENCE: &str = "tests/intent/fixtures/reference.toml";
const REFUSED: &str = "tests/intent/fixtures/refused.toml";
const MISSING: &str = "tests/intent/fixtures/no-such-file.toml";

/// `count` unlabelled objects of `family` in the root, free, as the board's layout leaves them.
pub fn seed_free(board: FakeBackend, family: Family, first: u32, count: u32) -> FakeBackend {
    (first..first + count).fold(board, |board, ordinal| {
        board.with_pool_object(
            DprcId::ROOT,
            ObservedPoolObject {
                object: ObjectRef::new(family, ordinal),
                label: RawLabel::from(""),
                plugged: false,
                drawn: false,
            },
        )
    })
}

/// A fresh board on `inventory`: root pools holding the free objects the board's layout
/// provides, nothing created by the tool yet.
pub fn fresh(inventory: Inventory) -> FakeBackend {
    let board = FakeBackend::new().with_inventory(inventory);
    let board = seed_free(board, Family::Dpbp, 0, 16);
    let board = seed_free(board, Family::Dpmcp, 16, 64);
    seed_free(board, Family::Dpcon, 80, 64)
}

/// A fresh board with sixteen CPUs and the reference dpmacs.
pub fn reference() -> FakeBackend {
    fresh(ref_inventory(16))
}

/// A board with nothing in its root pools at all.
pub fn empty() -> FakeBackend {
    FakeBackend::new().with_inventory(ref_inventory(16))
}

/// A board that has run a while: its root pools hold drawn and free objects the tool did not
/// make, and its board-wide dpbp pool has three left.
fn aged() -> FakeBackend {
    let mut inventory = ref_inventory(16);
    inventory.ceilings.insert(Family::Dpbp, Ceiling::Counted(3));
    let mut board = FakeBackend::new().with_inventory(inventory);
    let mut ordinal = 0;
    for (family, free, drawn) in [
        (Family::Dpbp, 6, 2),
        (Family::Dpmcp, 25, 3),
        (Family::Dpcon, 10, 30),
    ] {
        for index in 0..free + drawn {
            let drawn = index >= free;
            board = board.with_pool_object(
                DprcId::ROOT,
                ObservedPoolObject {
                    object: ObjectRef::new(family, ordinal),
                    label: RawLabel::from(""),
                    plugged: drawn,
                    drawn,
                },
            );
            ordinal += 1;
        }
    }
    board
}

/// An empty child container in the root labelled `label`, with `options`.
pub fn container_with(label: &str, options: Options) -> ObservedContainer {
    ObservedContainer {
        state: ContainerState::Populated,
        options,
        label: label.into(),
        placement: Container::Root,
        residents: BTreeMap::new(),
    }
}

fn container(label: &str) -> ObservedContainer {
    container_with(label, options_from_permissions(&dprc_default_options()))
}

/// The router's container already stands, empty, beside a container no tenant declares.
fn populated() -> FakeBackend {
    reference()
        .with_container(DprcId::new(2), container("router"))
        .with_container(DprcId::new(3), container("old"))
}

/// `text` with the intent header, compiled on `board` as the plan compiles it.
pub fn compiled(board: &FakeBackend, text: &str) -> Compiled {
    let intent = dpaa2_config::parse_str(&format!("[intent]\nschema = 1\n{text}")).unwrap();
    match dpaa2_tools::compile_on_board(board, intent).unwrap() {
        Gate::Admitted(_, compiled) => compiled,
        Gate::Refused(refusal) => panic!("the intent is refused: {refusal:?}"),
    }
}

/// A run allowed every disruption, to bring a board to a state.
pub fn disruptive() -> ConvergeConfig {
    ConvergeConfig {
        allow: Class::Disruptive,
        ..ConvergeConfig::default()
    }
}

/// Writes `text` as an intent file of its own and gives its path.
pub fn intent_file(text: &str) -> String {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let number = NEXT.fetch_add(1, Ordering::Relaxed);
    let path = std::env::temp_dir().join(format!("dpaa2ctl-plan-{}-{number}.toml", process::id()));
    std::fs::write(&path, format!("[intent]\nschema = 1\n{text}")).unwrap();
    path.display().to_string()
}

/// Runs `intent plan` on `board` with `file` and any further `options`.
pub fn plan_with(
    board: fn() -> FakeBackend,
    format: &str,
    file: &str,
    options: &[&str],
) -> (Exit, String, String) {
    let mut arguments = vec![
        "dpaa2ctl", "--format", format, "intent", "plan", "--intent", file,
    ];
    arguments.extend_from_slice(options);
    let (code, stdout, stderr) = run_on(&arguments, BoardOf(board));
    if code == Exit::Done {
        match format {
            "json" => assert_headline_is_the_rows(&stdout),
            _ => assert_plain_words(&stdout),
        }
    }
    (code, stdout, stderr)
}

/// The table of a plan that is produced, checked.
pub fn table(board: fn() -> FakeBackend, file: &str, options: &[&str]) -> String {
    let (code, stdout, stderr) = plan_with(board, "table", file, options);
    assert_eq!((code, stderr.as_str()), (Exit::Done, ""), "{stderr}");
    stdout
}

/// The JSON document of a plan that is produced, checked.
pub fn document(board: fn() -> FakeBackend, file: &str, options: &[&str]) -> serde_json::Value {
    let (code, stdout, stderr) = plan_with(board, "json", file, options);
    assert_eq!((code, stderr.as_str()), (Exit::Done, ""), "{stderr}");
    serde_json::from_str(&stdout).unwrap()
}

fn rank(class: &serde_json::Value) -> Option<u8> {
    match class.as_str()? {
        "hitless" => Some(0),
        "boundary" => Some(1),
        "disruptive" => Some(2),
        other => panic!("not a class: {other}"),
    }
}

/// The worst class the passes judge is the worst class of the rows that carry one, and there is
/// no worst class without a change.
pub fn assert_headline_is_the_rows(json: &str) {
    let document: serde_json::Value = serde_json::from_str(json).unwrap();
    let changes = document["changes"].as_array().unwrap();
    let rows = changes
        .iter()
        .chain(document["containers"].as_array().unwrap())
        .filter_map(|row| rank(&row["class"]))
        .max();
    let worst = rank(&document["headline"]["worst"]);
    assert_eq!(document["headline"]["changes"], changes.len());
    if changes.is_empty() {
        assert_eq!(worst, None, "{json}");
    } else {
        assert_eq!(worst, rows, "{json}");
    }
}

/// Numbers the scratch files of the process-reference check apart.
static SCRATCH: AtomicUsize = AtomicUsize::new(0);

/// No Rust debug form, no provenance anchor, and no process reference by the floor's check.
pub fn assert_plain_words(text: &str) {
    for debug in ['{', '}', '"', '[', ']'] {
        assert!(!text.contains(debug), "{debug:?} in {text}");
    }
    assert!(!text.contains("anchor"), "{text}");
    let number = SCRATCH.fetch_add(1, Ordering::Relaxed);
    let file =
        std::env::temp_dir().join(format!("dpaa2ctl-plan-text-{}-{number}.txt", process::id()));
    std::fs::write(&file, text).unwrap();
    let repository = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let output = process::Command::new("sh")
        .arg("scripts/checks/process-refs.sh")
        .arg("text")
        .arg(&file)
        .current_dir(repository)
        .output()
        .unwrap();
    std::fs::remove_file(&file).unwrap();
    assert!(output.status.success(), "{text}");
}

#[test]
fn a_plan_reports_a_table() {
    let stdout = table(reference, REFERENCE, &[]);
    assert!(
        stdout.starts_with("plan: 7 changes, worst disruptive\n"),
        "{stdout}"
    );
    snapshot!("table", stdout);
}

#[test]
fn a_plan_reports_one_json_document() {
    let (code, stdout, stderr) = plan_with(reference, "json", REFERENCE, &[]);
    assert_eq!(code, Exit::Done);
    assert_eq!(stderr, "");
    let document: serde_json::Value = serde_json::from_str(&stdout).unwrap();
    assert_eq!(document["kind"], "plan");
    assert_eq!(document["schema_version"], 1);
    assert_eq!(document["headline"]["worst"], "disruptive");
    assert_eq!(document["admission"]["verdict"], "admitted");
    snapshot!("json", stdout);
}

#[test]
fn the_headline_is_the_rows_on_every_board() {
    for board in [reference as fn() -> FakeBackend, empty, aged, populated] {
        let _ = document(board, REFERENCE, &[]);
        let _ = table(board, REFERENCE, &[]);
    }
}

#[test]
fn an_aged_board_is_judged_on_its_free_counts() {
    let stdout = table(aged, REFERENCE, &[]);
    assert!(stdout.contains("\nadmission: refused\n"), "{stdout}");
    snapshot!("aged_table", stdout);
    let (_, stdout, _) = plan_with(aged, "json", REFERENCE, &[]);
    snapshot!("aged_json", stdout);
}

#[test]
fn an_existing_child_is_populated_and_an_undeclared_one_is_listed() {
    let stdout = table(populated, REFERENCE, &[]);
    assert!(stdout.contains("\nprune: 1\n"), "{stdout}");
    snapshot!("populated_table", stdout);
    let (_, stdout, _) = plan_with(populated, "json", REFERENCE, &[]);
    snapshot!("populated_json", stdout);
}

#[test]
fn a_refused_intent_reports_each_refusal_on_stderr() {
    let (code, stdout, stderr) = plan_with(reference, "table", REFUSED, &[]);
    assert_eq!(code, Exit::Refused);
    assert_eq!(stdout, "");
    assert_eq!(stderr.matches("error[E01").count(), 2, "{stderr}");
    snapshot!("error_table", stderr);
}

#[test]
fn a_refused_intent_is_one_error_document() {
    let (code, stdout, stderr) = plan_with(reference, "json", REFUSED, &[]);
    assert_eq!(code, Exit::Refused);
    assert_eq!(stderr, "");
    let document: serde_json::Value = serde_json::from_str(&stdout).unwrap();
    assert_eq!(document["kind"], "error");
    assert_eq!(document["errors"].as_array().unwrap().len(), 2);
    snapshot!("error_json", stdout);
}

#[test]
fn a_missing_file_is_refused_and_named() {
    let (code, stdout, stderr) = plan_with(reference, "table", MISSING, &[]);
    assert_eq!(code, Exit::Refused);
    assert_eq!(stdout, "");
    assert!(stderr.starts_with("error[E0002]: "), "{stderr}");
    assert!(
        stderr.ends_with(&format!("\n  object: {MISSING}\n")),
        "{stderr}"
    );
    let (code, stdout, _) = plan_with(reference, "json", MISSING, &[]);
    assert_eq!(code, Exit::Refused);
    let document: serde_json::Value = serde_json::from_str(&stdout).unwrap();
    assert_eq!(document["errors"][0]["object"], MISSING);
}
