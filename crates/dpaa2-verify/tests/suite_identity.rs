//! Suite identity under backend forcing (mc-portal-backend design D16; mbt-harness
//! spec "The harness forces a backend without editing suites"): one frozen suite file,
//! hash-pinned, walks once forced onto restool and once forced onto the portal, entirely
//! against fakes, with no edit between the runs and equal verdicts. Suites and plans name
//! actions, never transports: a transport key in either refuses at parse.

use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;

use dpaa2_api::core::error::Error;
use dpaa2_api::core::family::Family;
use dpaa2_hal::families::dprc::{Connect, CreateDpdmux, CreateDpni, Disconnect};
use dpaa2_hal::{Capabilities, Carrier, Dprc, Frame, FslMcSysfs, ResponseFrame, TransportRefusal};
use dpaa2_hal::{Family as _, Verb as _};
use dpaa2_mc::portal_judgment::HeldCapabilities;
use dpaa2_mc::{Backend, DispatchMc, PortalMc, RestoolMc, RunOutcome, Runner};
use dpaa2_verify::board::adapter::parse_mbt_trace;
use dpaa2_verify::board::driver::{
    BoardIo, Decision, DriveConfig, Outcome, Prompt, RestoolRun, Southbound, StepRecord,
    drive_trace, parse_probe_plan,
};
use dpaa2_verify::board::generate::SuitePlan;
use dpaa2_verify::board::safety::{RunClass, TrafficClass};

/// The frozen suite: two dpni creates, a connect, a disconnect — every step one both
/// legs carry, so the identity is never vacuous.
const SUITE: &str = "models/board/V-TRAF-1/vtraf1.face6.itf.json";

/// The FNV-1a 64 pin of [`SUITE`]'s bytes.
const SUITE_PIN: u64 = 0xc8ec_96fc_e206_f60a;

/// The first ordinal either fake leg names a create with, so both legs bind alike.
const FIRST: u32 = 10;

fn repo(rel: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(rel)
}

fn fnv1a(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |h, &b| {
        (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
    })
}

/// A restool runner: a `--script` create names `<family>.<n>` from [`FIRST`]; everything
/// else succeeds silently. Keeps every argv.
struct FakeRunner {
    next: Cell<u32>,
    calls: Rc<RefCell<Vec<String>>>,
}

impl Runner for FakeRunner {
    fn run(&self, args: &[&str]) -> Result<String, Error> {
        Ok(self.run_capture(args)?.stdout)
    }

    fn run_capture(&self, args: &[&str]) -> Result<RunOutcome, Error> {
        self.calls.borrow_mut().push(args.join(" "));
        let stdout = if args.first() == Some(&"--script") {
            let n = self.next.get();
            self.next.set(n + 1);
            format!("{}.{n}\n", args[1])
        } else {
            String::new()
        };
        Ok(RunOutcome {
            stdout,
            stderr: String::new(),
            code: Some(0),
        })
    }
}

/// An echo-seeding portal carrier: each answer starts from the request's params, opens
/// mint one token, and a dpni or dpdmux create reads back the next ordinal from
/// [`FIRST`]. Keeps every command word.
struct EchoCarrier {
    next: u32,
    words: Rc<RefCell<Vec<dpaa2_hal::CommandId>>>,
}

impl Carrier for EchoCarrier {
    fn carry(&mut self, frame: Frame) -> Result<ResponseFrame, TransportRefusal> {
        let word = frame.command_id();
        self.words.borrow_mut().push(word);
        if word == Dprc::OPEN {
            return Ok(ResponseFrame::new(0, 0x0042));
        }
        let mut answer = ResponseFrame::new(0, frame.token());
        for at in 0..56 {
            answer.set_param_u8(at, frame.param_u8(at));
        }
        if word == CreateDpni::ID || word == CreateDpdmux::ID {
            answer.set_param_u32(0, self.next);
            self.next += 1;
        }
        Ok(answer)
    }
}

/// Read-back from one canned board: both created dpnis listed unplugged, and each
/// dpni `info` naming the other as its peer.
struct FakeBoard;

impl BoardIo for FakeBoard {
    fn restool(&mut self, argv: &[String]) -> RestoolRun {
        let stdout = match argv.get(1).map(String::as_str) {
            Some("show") => "dpni.10   unplugged\ndpni.11   unplugged\ndpdmux.10   unplugged\n",
            Some("info") => "endpoint: dpni.11, link is down\nlink status: 0 - down\n",
            _ => "",
        };
        RestoolRun {
            ok: true,
            stdout: stdout.to_owned(),
            stderr: String::new(),
        }
    }

    fn exec(&mut self, _argv: &[String]) -> (Option<i32>, String) {
        unreachable!("a trace run executes no hand-authored command")
    }

    fn sysfs_write(&mut self, _path: &str, _value: &str) -> bool {
        true
    }

    fn sysfs_read(&mut self, _path: &str) -> Option<String> {
        None
    }

    fn settle(&mut self) {}
}

/// An operator who steps through everything.
struct Stepper;

impl Prompt for Stepper {
    fn confirm(&mut self, _question: &str, _skippable: bool) -> Decision {
        Decision::Step
    }

    fn note(&mut self, _text: &str) {}
}

/// What one forced run left behind: its transcript and the traffic each leg saw.
struct Run {
    records: Vec<StepRecord>,
    restool_calls: Vec<String>,
    portal_words: Vec<dpaa2_hal::CommandId>,
}

/// Walks the suite at `rel` under `southbound`, over a dispatch of the fake restool and
/// fake portal legs built with that forcing's projection.
fn walk(rel: &str, southbound: Southbound) -> Run {
    let json = std::fs::read_to_string(repo(rel)).expect("read the frozen suite");
    let trace = parse_mbt_trace(&json).expect("parse the frozen suite");
    let restool_calls = Rc::new(RefCell::new(Vec::new()));
    let portal_words = Rc::new(RefCell::new(Vec::new()));
    let restool = RestoolMc::with_runner(
        FakeRunner {
            next: Cell::new(FIRST),
            calls: Rc::clone(&restool_calls),
        },
        dpaa2_mc::DEFAULT_CONTAINER,
    );
    let portal = PortalMc::new(
        EchoCarrier {
            next: FIRST,
            words: Rc::clone(&portal_words),
        },
        HeldCapabilities {
            effective: Capabilities::NET_ADMIN,
        },
        1,
        FslMcSysfs::new("dprc.1"),
    );
    let wire = DispatchMc::with_projection(
        restool,
        portal,
        dpaa2_api::core::model::DprcId::ROOT,
        &southbound.projection(),
        false,
    );
    let cfg = DriveConfig {
        run: RunClass {
            class: TrafficClass::ObjectLifecycleOnly,
            flagged: false,
        },
        learning: true,
        southbound,
        complete: false,
        rebind_settles: 1,
    };
    let mut transcript = Vec::new();
    let outcome = drive_trace(
        &trace,
        cfg,
        &wire,
        &mut FakeBoard,
        &mut Stepper,
        &mut transcript,
    )
    .expect("the walk runs");
    assert_eq!(outcome, Outcome::Completed);
    let records = std::str::from_utf8(&transcript)
        .unwrap()
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    let restool_calls = restool_calls.borrow().clone();
    let portal_words = portal_words.borrow().clone();
    Run {
        records,
        restool_calls,
        portal_words,
    }
}

/// The verdict of each step, as the transcript records it.
fn verdicts(run: &Run) -> Vec<String> {
    run.records
        .iter()
        .map(|r| {
            let v = r.verdict.as_ref().map(|v| (v.pass, v.mismatches.clone()));
            format!("{v:?}")
        })
        .collect()
}

/// The 6.2 identity gate: the hash-pinned suite walks under both forced backends with no
/// edit, every MC step carried on each leg, and the verdicts equal.
#[test]
fn one_frozen_suite_walks_unedited_under_both_forced_backends() {
    let before = std::fs::read(repo(SUITE)).unwrap();
    assert_eq!(fnv1a(&before), SUITE_PIN, "the frozen suite changed");

    let restool = walk(SUITE, Southbound::Restool);
    let portal = walk(SUITE, Southbound::Portal);

    assert_eq!(std::fs::read(repo(SUITE)).unwrap(), before, "no suite edit");
    assert_eq!(verdicts(&restool), verdicts(&portal));
    assert!(
        restool
            .records
            .iter()
            .filter(|r| r.verdict.as_ref().is_some_and(|v| v.pass))
            .count()
            >= 2,
        "the creates are judged and pass: {:?}",
        verdicts(&restool)
    );
    assert_eq!(restool.records.len(), portal.records.len());

    for (run, named) in [(&restool, "restool"), (&portal, "portal")] {
        let wired: Vec<_> = run
            .records
            .iter()
            .filter_map(|r| r.outcome.as_ref())
            .collect();
        assert_eq!(
            wired.len(),
            run.records.len(),
            "{named}: every step is an MC step"
        );
        assert!(
            wired
                .iter()
                .all(|o| o.starts_with("created") || o == &"applied"),
            "{named}: every step carried, none refused: {wired:?}"
        );
        assert!(run.records.iter().all(|r| r.southbound == named), "{named}");
    }
    let created = |run: &Run| {
        run.records
            .iter()
            .map(|r| r.created.clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(created(&restool), created(&portal));

    // Each forcing kept its leg's traffic to itself.
    assert!(!restool.restool_calls.is_empty() && restool.portal_words.is_empty());
    assert!(portal.restool_calls.is_empty() && !portal.portal_words.is_empty());
}

/// The campaign shape: one family routed onto the portal, the rest on the ledger
/// default. The dpdmux create rides the portal, every other step rides its ledger
/// backend, and the transcript names the route.
#[test]
fn one_routed_family_moves_and_the_rest_ride_the_ledger() {
    let route =
        Southbound::route(Family::Dpdmux, Backend::Portal).expect("dpdmux is a ledger family");
    let run = walk("models/board/V-DPDMUX-2/vdpdmux2.itf.json", route);

    assert!(run.portal_words.contains(&CreateDpdmux::ID));
    // dpni rides its ledger backend, the portal since the dpni flip (bead
    // dpaa2-controlplane-lah.27.4).
    assert!(run.portal_words.contains(&CreateDpni::ID));
    assert!(run.restool_calls.is_empty(), "{:?}", run.restool_calls);
    assert!(
        run.records
            .iter()
            .all(|r| r.southbound == "ledger, dpdmux routed to portal"),
        "{:?}",
        run.records
            .iter()
            .map(|r| &r.southbound)
            .collect::<Vec<_>>()
    );

    // A family outside the ledger has no portal leg to route onto.
    assert!(Southbound::route(Family::Dpci, Backend::Portal).is_err());
}

/// A route moves only its family: under `dpdmux=portal` the frozen suite's dprc
/// connect and disconnect, dprc still on the ledger's restool, never reach the portal.
/// This side left the V-DPDMUX-2 test when the dpni flip removed its last restool step;
/// it retires with 7.4 when the ledger goes all-portal.
#[test]
fn a_ledger_restool_family_stays_off_the_portal_under_a_route() {
    let route =
        Southbound::route(Family::Dpdmux, Backend::Portal).expect("dpdmux is a ledger family");
    let run = walk(SUITE, route);

    assert!(
        run.restool_calls
            .iter()
            .any(|c| c.starts_with("dprc connect")),
        "{:?}",
        run.restool_calls
    );
    assert!(!run.portal_words.contains(&Connect::ID));
    assert!(!run.portal_words.contains(&Disconnect::ID));
    assert!(run.portal_words.contains(&CreateDpni::ID));
}

/// Suites and plans carry no transport: a `southbound` or `backend` key refuses at
/// parse like any unknown key, and every committed plan still parses under that rule.
#[test]
fn suite_and_plan_inputs_refuse_a_transport_key() {
    let probes = r#"{"suite":"S","class":"lifecycle","southbound":"portal","steps":[]}"#;
    assert!(
        parse_probe_plan(probes)
            .unwrap_err()
            .contains("unknown field")
    );

    let dir = repo("models/board");
    let mut plans = 0;
    for entry in std::fs::read_dir(&dir).unwrap().flatten() {
        for file in std::fs::read_dir(entry.path())
            .into_iter()
            .flatten()
            .flatten()
        {
            let path = file.path();
            if !path.to_string_lossy().ends_with(".plan.json") {
                continue;
            }
            let json = std::fs::read_to_string(&path).unwrap();
            // Fit-check plans (`probes_file`) are a different shape; suite plans name a trace.
            if !json.contains("\"trace_file\"") {
                continue;
            }
            let plan: SuitePlan =
                serde_json::from_str(&json).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
            plans += 1;

            let mut tampered: serde_json::Value = serde_json::from_str(&json).unwrap();
            tampered["backend"] = "portal".into();
            assert!(serde_json::from_value::<SuitePlan>(tampered).is_err());
            if !plan.steps.is_empty() {
                let mut tampered: serde_json::Value = serde_json::from_str(&json).unwrap();
                tampered["steps"][0]["southbound"] = "portal".into();
                assert!(serde_json::from_value::<SuitePlan>(tampered).is_err());
            }
        }
    }
    assert!(plans > 0, "the committed plans were found");
}
