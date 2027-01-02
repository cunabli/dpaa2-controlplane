//! `--trace <FILE>` writes the invocation's exchanges with the board to a file
//! (nested-cli task 2.5; nested-cli design D11).

use std::fs;
use std::path::PathBuf;
use std::process::ExitCode;

use dpaa2_api::contract::fake::FakeBackend;
use dpaa2_api::core::error::Error;
use dpaa2_api::core::model::DprcId;
use dpaa2_cli::board::{BoardProvider, BoardVisitor, SeatFailure};
use dpaa2_cli::cli::BackendChoice;
use dpaa2_cli::error::exit::Exit;
use dpaa2_tools::orchestration::run::Run;
use dpaa2_trace::{CaptureLog, Provenance, SharedExporter};

use crate::common::{NoBoard, RecordingUdev, run_on};

/// The fake board, whose exchanges a scripted log feeds to the exporter: an answered dprc
/// open, a refused read, its answered resend, and a close. With `fail`, the command then
/// fails with that error instead of running.
struct ScriptedBoard {
    fail: Option<fn() -> Error>,
}

impl BoardProvider for ScriptedBoard {
    type Udev = RecordingUdev;

    fn udev(&self) -> RecordingUdev {
        RecordingUdev::default()
    }

    fn seat<V: BoardVisitor>(
        &self,
        root: DprcId,
        _backend: BackendChoice,
        exporter: Option<SharedExporter>,
        visitor: V,
    ) -> Result<ExitCode, SeatFailure> {
        let mut log = CaptureLog::new(Provenance::Synthetic);
        if let Some(exporter) = exporter {
            log.attach(exporter);
        }
        log.append([0x51; 64], [0x01; 64], "dprc", "open");
        log.refuse([0x15; 64], 16, "dprc", "get_obj_count");
        log.append([0x15; 64], [0x02; 64], "dprc", "get_obj_count");
        if let Some(fail) = self.fail {
            return Err(SeatFailure::Command(fail()));
        }
        log.append([0x80; 64], [0x03; 64], "dprc", "close");
        visitor
            .visit(Run::new(FakeBackend::new(), FakeBackend::new(), root))
            .map_err(SeatFailure::Command)
    }
}

const WORKING: ScriptedBoard = ScriptedBoard { fail: None };

/// A fresh path under the test programs' scratch directory.
fn scratch(name: &str) -> PathBuf {
    let path = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("trace-{name}.json"));
    let _ = fs::remove_file(&path);
    path
}

fn document(path: &PathBuf) -> serde_json::Value {
    serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap()
}

/// The (family, verb) of each attempt in a trace document.
fn verbs(document: &serde_json::Value) -> Vec<(String, String)> {
    document["attempts"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| {
            let word = |key: &str| row[key].as_str().unwrap().to_owned();
            (word("family"), word("verb"))
        })
        .collect()
}

#[test]
fn a_read_command_writes_its_exchanges_and_no_mutating_verb() {
    let path = scratch("read");
    let file = path.to_str().unwrap();
    let (code, _, _) = run_on(&["dpaa2ctl", "--trace", file, "mc", "wait-ready"], WORKING);
    assert_eq!(code, Exit::Done);
    let text = fs::read_to_string(&path).unwrap();
    let document = document(&path);
    assert_eq!(document["kind"], "trace");
    let verbs = verbs(&document);
    assert_eq!(verbs.len(), 4);
    for (_, verb) in &verbs {
        assert!(
            ["open", "close"].contains(&verb.as_str()) || verb.starts_with("get_"),
            "{verb}"
        );
    }
    insta::assert_snapshot!("trace", text);
}

#[test]
fn a_failing_command_still_writes_the_exchanges_before_the_failure() {
    let path = scratch("failing");
    let file = path.to_str().unwrap();
    let board = ScriptedBoard {
        fail: Some(|| Error::McStatus { status: 0x4 }),
    };
    let (code, _, stderr) = run_on(&["dpaa2ctl", "--trace", file, "mc", "wait-ready"], board);
    assert_eq!(code, Exit::Refused);
    assert!(stderr.starts_with("error[E0400]"), "{stderr}");
    let document = document(&path);
    let seqs: Vec<u64> = document["attempts"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| row["seq"].as_u64().unwrap())
        .collect();
    assert_eq!(seqs, [0, 1, 2]);
    assert_eq!(document["attempts"][1]["outcome"]["refused"]["errno"], 16);
}

#[test]
fn the_option_changes_no_output_and_no_exit() {
    for format in ["table", "json"] {
        let path = scratch(&format!("identical-{format}"));
        let file = path.to_str().unwrap();
        let without = run_on(
            &["dpaa2ctl", "--format", format, "mc", "wait-ready"],
            WORKING,
        );
        let with = run_on(
            &[
                "dpaa2ctl",
                "--format",
                format,
                "--trace",
                file,
                "mc",
                "wait-ready",
            ],
            WORKING,
        );
        assert_eq!(with, without, "{format}");
        assert!(path.is_file());
    }
}

#[test]
fn an_unwritable_file_refuses_before_the_board_is_asked() {
    let path = scratch("missing")
        .join("no-such-directory")
        .join("trace.json");
    let file = path.to_str().unwrap();
    let (code, stdout, stderr) =
        run_on(&["dpaa2ctl", "--trace", file, "mc", "wait-ready"], NoBoard);
    assert_eq!(code, Exit::Refused);
    assert_eq!(stdout, "");
    assert!(stderr.starts_with("error[E0002]: host-io: "), "{stderr}");
    assert!(!path.exists());
}

#[test]
fn explain_with_the_option_writes_no_file() {
    let path = scratch("explain");
    let file = path.to_str().unwrap();
    let (code, _, _) = run_on(
        &["dpaa2ctl", "--explain", "E0002", "--trace", file],
        NoBoard,
    );
    assert_eq!(code, Exit::Done);
    assert!(!path.exists());
}
