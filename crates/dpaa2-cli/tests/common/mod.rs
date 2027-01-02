//! Boards and buffers the test programs share (nested-cli task 2.1.1).

#![allow(dead_code)] // each test program uses its own slice of the module

pub mod board;

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::io::Write;
use std::path::Path;
use std::process::{self, ExitCode};
use std::rc::Rc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use dpaa2_api::contract::fake::FakeBackend;
use dpaa2_api::core::error::Error;
use dpaa2_api::core::model::DprcId;
use dpaa2_cli::board::{BoardProvider, BoardVisitor, SeatFailure};
use dpaa2_cli::cli::BackendChoice;
use dpaa2_cli::error::exit::Exit;
use dpaa2_cli::error::refusal::BoardNotAccessible;
use dpaa2_cli::report::color::TerminalFacts;
use dpaa2_tools::link::Udev;
use dpaa2_tools::orchestration::run::Run;
use dpaa2_trace::SharedExporter;

/// The interface names a udev changed, from the kernel's name to the new one.
pub type Renamed = Rc<RefCell<BTreeMap<String, String>>>;

/// A udev that keeps each call the host step makes and renames nothing; a renaming one makes
/// each trigger land, a refusing one fails every reload (nested-cli task 4.2), and a failing
/// one fails every trigger.
#[derive(Clone, Default)]
pub struct RecordingUdev {
    calls: Rc<RefCell<Vec<String>>>,
    renamed: Renamed,
    renames: bool,
    refuses: bool,
    fails: bool,
}

impl RecordingUdev {
    /// A udev whose every trigger renames the interface to its target.
    pub fn renaming() -> Self {
        Self {
            renames: true,
            ..Self::default()
        }
    }

    /// The renames made so far, shared with the board's kernel side.
    pub fn renamed(&self) -> Renamed {
        Rc::clone(&self.renamed)
    }

    /// A udev whose every reload fails.
    pub fn refusing() -> Self {
        Self {
            refuses: true,
            ..Self::default()
        }
    }

    /// A udev whose every trigger fails.
    pub fn failing() -> Self {
        Self {
            fails: true,
            ..Self::default()
        }
    }

    /// Each call so far, in order: `reload`, or `trigger <interface> <target>`.
    pub fn calls(&self) -> Vec<String> {
        self.calls.borrow().clone()
    }
}

impl Udev for RecordingUdev {
    fn reload(&self) -> Result<(), Error> {
        self.calls.borrow_mut().push("reload".to_owned());
        if self.refuses {
            return Err(Error::Backend(
                "udevadm control --reload: exit status: 1".to_owned(),
            ));
        }
        Ok(())
    }

    fn trigger(&self, interface: &str, target: &str) -> Result<(), Error> {
        self.calls
            .borrow_mut()
            .push(format!("trigger {interface} {target}"));
        if self.fails {
            return Err(Error::Backend(format!(
                "udevadm trigger for {interface} did not succeed: exit status: 1"
            )));
        }
        if self.renames {
            self.renamed
                .borrow_mut()
                .insert(interface.to_owned(), target.to_owned());
        }
        Ok(())
    }
}

/// Hands out the library's fake board.
pub struct FakeBoard;

impl BoardProvider for FakeBoard {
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
        let board = || FakeBackend::new().with_root(root);
        visitor
            .visit(Run::new(board(), board(), root))
            .map_err(SeatFailure::Command)
    }
}

/// Hands out the fake board its function builds; the kernel side is a second board built by the
/// same function, so both sides read the same facts.
pub struct BoardOf(pub fn() -> FakeBackend);

impl BoardProvider for BoardOf {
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
        let board = || (self.0)().with_root(root);
        visitor
            .visit(Run::new(board(), board(), root))
            .map_err(SeatFailure::Command)
    }
}

/// Fails the test if a command asks for a board.
pub struct NoBoard;

impl BoardProvider for NoBoard {
    type Udev = RecordingUdev;

    fn udev(&self) -> RecordingUdev {
        RecordingUdev::default()
    }

    fn seat<V: BoardVisitor>(
        &self,
        _root: DprcId,
        _backend: BackendChoice,
        _exporter: Option<SharedExporter>,
        _visitor: V,
    ) -> Result<ExitCode, SeatFailure> {
        panic!("the board was asked for");
    }
}

/// Seats the fake board, but the command fails on it with the error made by its function.
pub struct FailingBoard(pub fn() -> Error);

impl BoardProvider for FailingBoard {
    type Udev = RecordingUdev;

    fn udev(&self) -> RecordingUdev {
        RecordingUdev::default()
    }

    fn seat<V: BoardVisitor>(
        &self,
        _root: DprcId,
        _backend: BackendChoice,
        _exporter: Option<SharedExporter>,
        _visitor: V,
    ) -> Result<ExitCode, SeatFailure> {
        Err(SeatFailure::Command((self.0)()))
    }
}

/// A board whose root container's device does not open, for the reason given.
pub struct UnseatedBoard(pub &'static str);

impl BoardProvider for UnseatedBoard {
    type Udev = RecordingUdev;

    fn udev(&self) -> RecordingUdev {
        RecordingUdev::default()
    }

    fn seat<V: BoardVisitor>(
        &self,
        root: DprcId,
        _backend: BackendChoice,
        _exporter: Option<SharedExporter>,
        _visitor: V,
    ) -> Result<ExitCode, SeatFailure> {
        Err(SeatFailure::NotSeated(BoardNotAccessible {
            object: format!("/dev/{root}"),
            reason: self.0.to_owned(),
        }))
    }
}

/// A stderr the test reads back after `run` has its clone.
#[derive(Clone, Default)]
pub struct Shared(Arc<Mutex<Vec<u8>>>);

impl Shared {
    pub fn text(&self) -> String {
        String::from_utf8(self.0.lock().unwrap().clone()).unwrap()
    }
}

impl Write for Shared {
    fn write(&mut self, buffer: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().write(buffer)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// Runs into a stdout that is not a terminal, with no color variable set.
pub fn run_on(arguments: &[&str], provider: impl BoardProvider) -> (Exit, String, String) {
    run_with(arguments, &TerminalFacts::default(), provider)
}

pub fn run_with(
    arguments: &[&str],
    terminal: &TerminalFacts,
    provider: impl BoardProvider,
) -> (Exit, String, String) {
    let (mut stdout, stderr) = (Vec::new(), Shared::default());
    let code = dpaa2_cli::run(arguments, terminal, provider, &mut stdout, stderr.clone());
    (code, String::from_utf8(stdout).unwrap(), stderr.text())
}

/// Whether every escape sequence in `text` sets only bold, green, yellow or red, or resets.
pub fn only_basic_styles(text: &str) -> bool {
    text.split('\x1b').skip(1).all(|sequence| {
        sequence
            .strip_prefix('[')
            .and_then(|rest| rest.split_once('m'))
            .is_some_and(|(parameters, _)| {
                parameters
                    .split(';')
                    .all(|p| ["", "0", "1", "31", "32", "33"].contains(&p))
            })
    })
}

/// Writes `text` as an intent file of its own and gives its path.
pub fn intent_file(text: &str) -> String {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let number = NEXT.fetch_add(1, Ordering::Relaxed);
    let path = std::env::temp_dir().join(format!("dpaa2ctl-plan-{}-{number}.toml", process::id()));
    std::fs::write(&path, format!("[intent]\nschema = 1\n{text}")).unwrap();
    path.display().to_string()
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
