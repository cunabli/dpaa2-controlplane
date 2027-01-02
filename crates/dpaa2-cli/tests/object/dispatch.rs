//! Object reads judge nothing and change nothing: they need no intent and send only reads
//! (nested-cli task 5.1; nested-cli task 5.3; nested-cli task 5.4).

use std::cell::RefCell;
use std::fs;
use std::path::PathBuf;
use std::process::ExitCode;
use std::rc::Rc;

use dpaa2_api::contract::fake::FakeBackend;
use dpaa2_api::core::error::Error;
use dpaa2_api::core::model::{DprcId, MacAddr};
use dpaa2_cli::board::{BoardProvider, BoardVisitor, SeatFailure};
use dpaa2_cli::cli::BackendChoice;
use dpaa2_cli::error::exit::Exit;
use dpaa2_mc::{RestoolMc, Runner};
use dpaa2_tools::orchestration::run::Run;
use dpaa2_trace::SharedExporter;

use crate::common::board::Kept;
use crate::common::{BoardOf, FakeBoard, RecordingUdev, run_on};

/// The object reads this change offers, on the root container.
const READS: [&[&str]; 2] = [&["list"], &["show", "dprc.1"]];

#[test]
fn a_read_needs_no_intent_file() {
    for read in READS {
        let mut arguments = vec![
            "dpaa2ctl",
            "--config",
            "/no/such/directory/topology.toml",
            "object",
            "dprc",
        ];
        arguments.extend_from_slice(read);
        let (code, _, stderr) = run_on(&arguments, FakeBoard);
        assert_eq!((code, stderr.as_str()), (Exit::Done, ""), "{read:?}");
    }
}

/// A restool runner that answers every command with one root listing, which also carries the
/// link status a `dpni info` reads, and keeps each call.
struct KeepingRunner(Rc<RefCell<Vec<String>>>);

impl Runner for KeepingRunner {
    fn run(&self, args: &[&str]) -> Result<String, Error> {
        self.0.borrow_mut().push(args.join(" "));
        Ok("dprc.1 contains 2 objects:\n\
            object          label           plugged-state\n\
            dprc.2          neta            plugged\n\
            dpni.0                          plugged\n\
            dpbp.0                          plugged\n\
            link status: 0 - down\n"
            .to_owned())
    }
}

/// Seats the restool backend on a keeping runner that shares its calls with the test.
struct KeepingBoard(Rc<RefCell<Vec<String>>>);

impl BoardProvider for KeepingBoard {
    type Udev = RecordingUdev;

    fn udev(&self) -> RecordingUdev {
        RecordingUdev::default()
    }

    fn seat<V: BoardVisitor>(
        &self,
        root: DprcId,
        _backend: BackendChoice,
        _exporter: Option<SharedExporter>,
        visitor: V,
    ) -> Result<ExitCode, SeatFailure> {
        let mc = RestoolMc::with_runner(KeepingRunner(Rc::clone(&self.0)), root);
        visitor
            .visit(Run::new(mc, FakeBackend::new(), root))
            .map_err(SeatFailure::Command)
    }
}

#[test]
fn a_read_leaves_no_mark() {
    for read in READS {
        let path = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
            .join(format!("object-read-{}.json", read.join("-")));
        let file = path.to_str().unwrap();
        let calls = Rc::new(RefCell::new(Vec::new()));
        let mut arguments = vec!["dpaa2ctl", "--trace", file, "object", "dprc"];
        arguments.extend_from_slice(read);
        let (code, stdout, stderr) = run_on(&arguments, KeepingBoard(Rc::clone(&calls)));
        assert_eq!((code, stderr.as_str()), (Exit::Done, ""), "{read:?}");
        assert!(stdout.contains("dprc.2"), "{stdout}");
        assert_eq!(calls.take(), ["dprc show dprc.1"], "{read:?}");
        let document: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(document["kind"], "trace");
        for attempt in document["attempts"].as_array().unwrap() {
            let verb = attempt["verb"].as_str().unwrap();
            assert!(
                ["open", "close"].contains(&verb) || verb.starts_with("get_"),
                "{verb}"
            );
        }
    }
}

#[test]
fn a_dpni_or_pool_show_needs_no_intent_and_leaves_no_mark() {
    for (family, object) in [("dpni", "dpni.0"), ("dpbp", "dpbp.0")] {
        let path = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
            .join(format!("object-read-{family}-show.json"));
        let calls = Rc::new(RefCell::new(Vec::new()));
        let arguments = [
            "dpaa2ctl",
            "--config",
            "/no/such/directory/topology.toml",
            "--trace",
            path.to_str().unwrap(),
            "object",
            family,
            "show",
            object,
        ];
        let (code, stdout, stderr) = run_on(&arguments, KeepingBoard(Rc::clone(&calls)));
        assert_eq!((code, stderr.as_str()), (Exit::Done, ""), "{object}");
        assert!(stdout.starts_with(&format!("id: {object}\n")), "{stdout}");
        let calls = calls.take();
        assert_ne!(calls, Vec::<String>::new());
        for call in &calls {
            assert!(
                call.starts_with("dprc show ") || call.starts_with("dpni info "),
                "{calls:?}"
            );
        }
        let document: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
        for attempt in document["attempts"].as_array().unwrap() {
            let verb = attempt["verb"].as_str().unwrap();
            assert!(
                ["open", "close"].contains(&verb) || verb.starts_with("get_"),
                "{verb}"
            );
        }
    }
}

/// A restool runner whose root holds dpmac.7, read back as a PHY port; it keeps each call.
struct PortRunner(Rc<RefCell<Vec<String>>>);

impl Runner for PortRunner {
    fn run(&self, args: &[&str]) -> Result<String, Error> {
        self.0.borrow_mut().push(args.join(" "));
        if args.starts_with(&["dpmac", "info"]) {
            let mac = MacAddr::new([2, 0, 0, 0, 0, 7]);
            return Ok(format!(
                "DPMAC ethernet interface: DPMAC_ETH_IF_XFI\n\
                 DPMAC link type: DPMAC_LINK_TYPE_PHY\nMAC address: {mac}\n\
                 maximum supported rate 10000 Mbps\n"
            ));
        }
        Ok("dprc.1 contains 1 objects:\n\
            object          label           plugged-state\n\
            dpmac.7                         plugged\n"
            .to_owned())
    }
}

/// Seats the restool backend on a port runner that shares its calls with the test.
struct PortBoard(Rc<RefCell<Vec<String>>>);

impl BoardProvider for PortBoard {
    type Udev = RecordingUdev;

    fn udev(&self) -> RecordingUdev {
        RecordingUdev::default()
    }

    fn seat<V: BoardVisitor>(
        &self,
        root: DprcId,
        _backend: BackendChoice,
        _exporter: Option<SharedExporter>,
        visitor: V,
    ) -> Result<ExitCode, SeatFailure> {
        let mc = RestoolMc::with_runner(PortRunner(Rc::clone(&self.0)), root);
        visitor
            .visit(Run::new(mc, FakeBackend::new(), root))
            .map_err(SeatFailure::Command)
    }
}

#[test]
fn a_dpmac_show_needs_no_intent_and_leaves_no_mark() {
    let path = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("object-read-dpmac-show.json");
    let calls = Rc::new(RefCell::new(Vec::new()));
    let arguments = [
        "dpaa2ctl",
        "--config",
        "/no/such/directory/topology.toml",
        "--trace",
        path.to_str().unwrap(),
        "object",
        "dpmac",
        "show",
        "dpmac.7",
    ];
    let (code, stdout, stderr) = run_on(&arguments, PortBoard(Rc::clone(&calls)));
    assert_eq!((code, stderr.as_str()), (Exit::Done, ""));
    assert!(stdout.starts_with("id: dpmac.7\n"), "{stdout}");
    let calls = calls.take();
    assert_ne!(calls, Vec::<String>::new());
    for call in &calls {
        assert!(
            call.starts_with("dprc show ") || call.starts_with("dpmac info "),
            "{calls:?}"
        );
    }
    let document: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
    for attempt in document["attempts"].as_array().unwrap() {
        let verb = attempt["verb"].as_str().unwrap();
        assert!(
            ["open", "close"].contains(&verb) || verb.starts_with("get_"),
            "{verb}"
        );
    }
}

// Every board the object tests seat hands out the wire-primitive port beside the other two,
// and a read still runs on it (object-mutations task 1.1).
#[test]
fn a_read_runs_on_every_test_board() {
    let arguments = ["dpaa2ctl", "object", "dprc", "list"];
    let calls = || Rc::new(RefCell::new(Vec::new()));
    let runs = [
        run_on(&arguments, FakeBoard),
        run_on(&arguments, BoardOf(FakeBackend::new)),
        run_on(&arguments, Kept::new(FakeBackend::new())),
        run_on(&arguments, KeepingBoard(calls())),
        run_on(&arguments, PortBoard(calls())),
    ];
    for (code, _, stderr) in runs {
        assert_eq!((code, stderr.as_str()), (Exit::Done, ""));
    }
}
