//! Error-surface replay: every row of the authored error corpus in the
//! interface-descriptor IR export replays through both backends' error mapping, and the
//! recorded verdict is re-derived from the two legs, never trusted
//! (mc-portal-backend design D14; the twin-side re-derivation rule).
//!
//! The restool leg feeds the row's stderr line to [`RestoolMc`] through a runner, so the
//! shim's own `run_verb` parse types it. The portal leg refuses the row's errno at the
//! carrier, so the session's preflight, `errno_of`, [`judge`](crate::portal_judgment::judge),
//! and `api_error` type it.

use std::collections::BTreeSet;
use std::io;

use dpaa2_api::contract::McControl;
use dpaa2_api::core::error::Error;
use dpaa2_api::core::model::{DpmacId, DpniId, MacAddr};
use dpaa2_api::families::dpmac::CounterReadout;
use dpaa2_api::families::dpni::DpniOpt;
use dpaa2_hal::families::dpmac::GetCounter;
use dpaa2_hal::families::dpni::{GetAttributes, SetPrimaryMac};
use dpaa2_hal::{
    Capabilities, Carrier, CommandId, Dpni, Frame, FslMcSysfs, McStatus, ResponseFrame,
    TransportRefusal, Verb,
};

use crate::PortalMc;
use crate::portal::{NamedCarrier, PortalError, send, session};
use crate::portal_backend::api_error;
use crate::portal_judgment::{HeldCapabilities, Refusal, Transport, judge};
use crate::restool::{DEFAULT_CONTAINER, RestoolMc, dpni_opt_bit};
use crate::runner::{RunOutcome, Runner};

/// The silicon export: it carries the error surface.
const SILICON_JSON: &str = include_str!("../../../data/dpaa2/lx2160a/gen/lx2160a.json");

/// The errnos [`judge`](crate::portal_judgment::judge) names; every other errno is its
/// default arm. The single source the table's totality is checked against.
const JUDGED: [(&str, i32); 14] = [
    ("EPERM", 1),
    ("ENOENT", 2),
    ("EIO", 5),
    ("ENXIO", 6),
    ("EBADF", 9),
    ("ENOMEM", 12),
    ("EACCES", 13),
    ("EFAULT", 14),
    ("EBUSY", 16),
    ("ENODEV", 19),
    ("ENOTTY", 25),
    ("ETIMEDOUT", 110),
    ("ENAVAIL", 119),
    ("ENOTSUPP", 524),
];

const HELD: HeldCapabilities = HeldCapabilities {
    effective: Capabilities::NET_ADMIN,
};
const LACKING: HeldCapabilities = HeldCapabilities {
    effective: Capabilities::NONE,
};
const TOKEN: u16 = 0x0777;
const MAC: [u8; 6] = [2, 0, 0, 0, 0, 7];

/// One errno-table row of the export.
#[derive(Clone)]
struct ErrnoRow {
    case: String,
    symbol: String,
    errno: i32,
    capability_held: Option<bool>,
    guess: Option<u8>,
    message: String,
    verdict: String,
    candidates: Option<(u8, String)>,
}

/// One policy row of the export.
#[derive(Clone)]
struct PolicyRow {
    case: String,
    verdict: String,
}

fn surface() -> serde_json::Value {
    let ir: serde_json::Value = serde_json::from_str(SILICON_JSON).unwrap();
    ir["error_surface"].clone()
}

fn errno_rows() -> Vec<ErrnoRow> {
    surface()["errno"]
        .as_array()
        .expect("the IR exports an errno table")
        .iter()
        .map(|row| ErrnoRow {
            case: row["case"].as_str().unwrap().to_owned(),
            symbol: row["errno"]["name"].as_str().unwrap().to_owned(),
            errno: i32::try_from(row["errno"]["number"].as_u64().unwrap()).unwrap(),
            capability_held: row["capability_held"].as_bool(),
            guess: row["restool"]["guess"]
                .as_u64()
                .map(|g| u8::try_from(g).unwrap()),
            message: row["restool"]["message"].as_str().unwrap().to_owned(),
            verdict: row["verdict"].as_str().unwrap().to_owned(),
            candidates: row.get("candidates").map(|c| {
                (
                    u8::try_from(c["firmware"].as_u64().unwrap()).unwrap(),
                    c["transport"].as_str().unwrap().to_owned(),
                )
            }),
        })
        .collect()
}

fn policy_rows() -> Vec<PolicyRow> {
    surface()["policy"]
        .as_array()
        .expect("the IR exports policy rows")
        .iter()
        .map(|row| PolicyRow {
            case: row["case"].as_str().unwrap().to_owned(),
            verdict: row["verdict"].as_str().unwrap().to_owned(),
        })
        .collect()
}

/// A restool run that prints `stdout` and `stderr` and exits with `code`, every call.
struct Restool(RunOutcome);

impl Runner for Restool {
    fn run(&self, args: &[&str]) -> Result<String, Error> {
        let out = self.run_capture(args)?;
        if out.code == Some(0) {
            Ok(out.stdout)
        } else {
            Err(Error::Backend(out.stderr))
        }
    }

    fn run_capture(&self, _args: &[&str]) -> Result<RunOutcome, Error> {
        Ok(self.0.clone())
    }
}

fn restool(stdout: &str, stderr: &str, code: i32) -> RestoolMc<Restool> {
    RestoolMc::with_runner(
        Restool(RunOutcome {
            stdout: stdout.to_owned(),
            stderr: stderr.to_owned(),
            code: Some(code),
        }),
        DEFAULT_CONTAINER,
    )
}

/// A portal that answers every frame status-only under one token, writes `options`
/// into a dpni `GET_ATTR` answer, and refuses `refuse` with `errno`.
struct Portal {
    refuse: CommandId,
    errno: i32,
    options: u32,
}

impl Carrier for Portal {
    fn carry(&mut self, frame: Frame) -> Result<ResponseFrame, TransportRefusal> {
        let word = frame.command_id();
        if word == self.refuse {
            return Err(refusal(self.errno));
        }
        let mut answer = ResponseFrame::new(0, TOKEN);
        if word == GetAttributes::ID {
            answer.set_param_u32(0, self.options);
        }
        Ok(answer)
    }
}

impl NamedCarrier for Portal {}

/// The refusal a failed ioctl carries for `errno`, as hal classifies it
/// (`dpaa2-hal` `TransportRefusal::from_ioctl_error`).
fn refusal(errno: i32) -> TransportRefusal {
    match errno {
        13 => TransportRefusal::WhitelistDenied,
        16 => TransportRefusal::Busy,
        110 => TransportRefusal::TimedOut,
        _ => TransportRefusal::Io(io::Error::from_raw_os_error(errno)),
    }
}

/// The restool leg: the row's stderr line on a refused `dpni update --mac-addr`.
fn restool_leg(row: &ErrnoRow) -> Error {
    restool("", &row.message, 1)
        .set_mac(DpniId::new(7), MacAddr::new(MAC))
        .expect_err("restool exited non-zero")
}

/// The portal leg: the row's errno on a capability-requiring `SET_PRIM_MAC`, judged
/// under the row's capability context.
fn portal_leg(row: &ErrnoRow) -> (PortalError, Error) {
    let caps = if row.capability_held == Some(false) {
        LACKING
    } else {
        HELD
    };
    let mut carrier = Portal {
        refuse: SetPrimaryMac::ID,
        errno: row.errno,
        options: 0,
    };
    let judged = session::<Dpni, _, _>(&mut carrier, caps, 7, |handle, carrier| {
        send(handle, carrier, caps, SetPrimaryMac(MAC))
    })
    .expect_err("the portal refused");
    (judged, api_error(judged))
}

/// The twin check shared by both row kinds: equal legs must be recorded equal, and a
/// recorded divergence must still diverge.
fn twin(case: &str, verdict: &str, restool: &str, portal: &str) -> Result<(), String> {
    match (verdict == "equal", restool == portal) {
        (true, false) => Err(format!(
            "{case}: recorded equal but diverges: restool {restool}, portal {portal}"
        )),
        (false, true) => Err(format!(
            "{case}: recorded {verdict} but replays equal: {restool}"
        )),
        _ => Ok(()),
    }
}

/// Replays one errno row and checks its recorded verdict against the two legs.
fn check_errno(row: &ErrnoRow) -> Result<(), String> {
    let restool = restool_leg(row);
    let (judged, portal) = portal_leg(row);
    twin(
        &row.case,
        &row.verdict,
        &format!("{restool:?}"),
        &format!("{portal:?}"),
    )?;
    // restool's reading: its guessed status, or its untyped fall-through line.
    let restool_reads_guess = match row.guess {
        Some(guess) => matches!(restool, Error::McStatus { status } if status == guess),
        None => matches!(&restool, Error::RestoolGuard { detail } if *detail == row.message),
    };
    let holds = restool_reads_guess
        && match row.verdict.as_str() {
            "equal" => true,
            "ambiguity-preserved" => matches!(
                judged,
                PortalError::Refused(Refusal::Ambiguous { firmware, .. })
                    if firmware.map(McStatus::code) == row.guess
            ),
            "never-reached-the-firmware" => matches!(
                judged,
                PortalError::CapabilityMissing(_)
                    | PortalError::Refused(
                        Refusal::CapabilityGate | Refusal::Transport(Transport::Kernel(_))
                    )
            ),
            "kernel-or-firmware-busy" => {
                judged == PortalError::Refused(Refusal::Transport(Transport::Busy))
                    && row.candidates.as_ref().map(|(f, t)| (Some(*f), t.as_str()))
                        == Some((row.guess, "busy"))
            }
            "kernel-or-firmware-timeout" => {
                judged == PortalError::Refused(Refusal::Transport(Transport::TimedOut))
                    && row.candidates.as_ref().map(|(f, t)| (Some(*f), t.as_str()))
                        == Some((row.guess, "timed-out"))
            }
            _ => false,
        };
    if holds {
        Ok(())
    } else {
        Err(format!(
            "{}: verdict {} does not hold: restool {restool:?}, portal {judged:?}",
            row.case, row.verdict
        ))
    }
}

/// The dpmac counters restool prints before a refused one ends the list
/// (`restool/dpmac_commands.c`:311-331).
fn dpmac_info_cut_short() -> String {
    let full = include_str!("../tests/fixtures/dpmac_info_phy.txt");
    let kept = full
        .lines()
        .position(|line| line == "Counters:")
        .expect("the fixture lists counters")
        + 4;
    full.lines().take(kept).collect::<Vec<_>>().join("\n")
}

/// Replays one policy row through both backends' real guard paths.
fn check_policy(row: &PolicyRow) -> Result<(), String> {
    let (restool, portal) = match row.case.as_str() {
        "dpni-no-mac-filter" => {
            // restool prints its guard and still exits 0 (`restool/dpni_commands.c`:2031-2041).
            let restool = restool(
                "",
                "Cannot set MAC address when DPNI_OPT_NO_MAC_FILTER is set!\n",
                0,
            )
            .set_mac(DpniId::new(7), MacAddr::new(MAC))
            .map(|()| "set".to_owned());
            let portal = PortalMc::new(
                Portal {
                    refuse: SetPrimaryMac::ID,
                    errno: 5,
                    options: dpni_opt_bit(DpniOpt::NoMacFilter),
                },
                HELD,
                1,
                FslMcSysfs::new(DEFAULT_CONTAINER),
            )
            .set_mac(DpniId::new(7), MacAddr::new(MAC))
            .map(|()| "set".to_owned());
            (restool, portal)
        }
        "dpmac-counter-refusal" => {
            // restool drops the counter refusal and exits 0 (`restool/dpmac_commands.c`:480-482).
            let restool = restool(
                &dpmac_info_cut_short(),
                "MC error: Configuration error (status 0x6)\n",
                0,
            )
            .observe_dpmac(DpmacId::new(7))
            .and_then(|observed| match observed.counters {
                CounterReadout::VersionSignal { .. } => Ok("version signal".to_owned()),
                other @ CounterReadout::Vocabulary(_) => {
                    Err(Error::Backend(format!("unexpected counters {other:?}")))
                }
            });
            // Any refusal will do; ENXIO is one restool would print as above.
            let portal = PortalMc::new(
                Portal {
                    refuse: GetCounter::ID,
                    errno: 6,
                    options: 0,
                },
                HELD,
                1,
                FslMcSysfs::new(DEFAULT_CONTAINER),
            )
            .observe_dpmac(DpmacId::new(7))
            .map(|_| "observed".to_owned());
            (restool, portal)
        }
        other => return Err(format!("{other}: no replay for this policy row")),
    };
    let (restool, portal) = (format!("{restool:?}"), format!("{portal:?}"));
    twin(&row.case, &row.verdict, &restool, &portal)?;
    let holds = match row.verdict.as_str() {
        "equal" => true,
        "typed-over-silent-success" => restool.starts_with("Ok(") && portal.starts_with("Err("),
        _ => false,
    };
    if holds {
        Ok(())
    } else {
        Err(format!(
            "{}: verdict {} does not hold: restool {restool}, portal {portal}",
            row.case, row.verdict
        ))
    }
}

/// Every failure the corpus replay finds.
fn replay(errno: &[ErrnoRow], policy: &[PolicyRow]) -> Vec<String> {
    errno
        .iter()
        .map(check_errno)
        .chain(policy.iter().map(check_policy))
        .filter_map(Result::err)
        .collect()
}

// Spec scenario "Corpus rows agree across backends".
#[test]
fn corpus_rows_agree_across_backends() {
    let failures = replay(&errno_rows(), &policy_rows());
    assert!(failures.is_empty(), "{failures:#?}");
}

// Spec scenario "A stale divergence record fails the gate": a row flipped in memory to
// a divergence that replays equal is refused, and so is the converse.
#[test]
fn a_stale_divergence_record_fails_the_gate() {
    let mut rows = errno_rows();
    let eacces = rows.iter_mut().find(|row| row.case == "eacces").unwrap();
    eacces.verdict = "ambiguity-preserved".to_owned();
    let failures = replay(&rows, &[]);
    assert_eq!(failures.len(), 1, "{failures:#?}");
    assert!(failures[0].starts_with("eacces: recorded ambiguity-preserved but replays equal"));

    let mut rows = errno_rows();
    let eio = rows.iter_mut().find(|row| row.case == "eio").unwrap();
    eio.verdict = "equal".to_owned();
    let failures = replay(&rows, &[]);
    assert_eq!(failures.len(), 1, "{failures:#?}");
    assert!(failures[0].starts_with("eio: recorded equal but diverges"));
}

// A divergence recorded in the wrong class fails, on both row kinds.
#[test]
fn a_misclassified_divergence_fails_the_gate() {
    let mut rows = errno_rows();
    let enoent = rows.iter_mut().find(|row| row.case == "enoent").unwrap();
    enoent.verdict = "ambiguity-preserved".to_owned();
    let failures = replay(&rows, &[]);
    assert_eq!(failures.len(), 1, "{failures:#?}");
    assert!(failures[0].starts_with("enoent: verdict ambiguity-preserved does not hold"));

    let mut policy = policy_rows();
    policy[0].verdict = "never-reached-the-firmware".to_owned();
    let failures = replay(&[], &policy);
    assert_eq!(failures.len(), 1, "{failures:#?}");
}

// The table is total: one row per errno judge() names, both EPERM contexts, and one
// default-arm row; judge() names no errno outside the list.
#[test]
fn the_errno_table_is_total_over_judge() {
    let required = SetPrimaryMac::REQUIRES;
    for errno in 1..=600 {
        let named = JUDGED.iter().any(|&(_, number)| number == errno);
        let default = judge(errno, required, HELD)
            == Refusal::Ambiguous {
                firmware: None,
                transport: Transport::Kernel(errno),
            };
        assert_eq!(named, !default, "errno {errno}");
    }
    let rows = errno_rows();
    let listed: BTreeSet<(String, i32)> = rows
        .iter()
        .filter(|row| row.case != "default-arm")
        .map(|row| (row.symbol.clone(), row.errno))
        .collect();
    let judged: BTreeSet<(String, i32)> = JUDGED
        .iter()
        .map(|&(name, number)| (name.to_owned(), number))
        .collect();
    assert_eq!(listed, judged);
    let default: Vec<_> = rows
        .iter()
        .filter(|row| row.case == "default-arm")
        .collect();
    assert_eq!(default.len(), 1);
    assert!(!JUDGED.iter().any(|&(_, number)| number == default[0].errno));
    let eperm: BTreeSet<_> = rows
        .iter()
        .filter(|row| row.symbol == "EPERM")
        .map(|row| row.capability_held)
        .collect();
    assert_eq!(eperm, BTreeSet::from([Some(false), Some(true)]));
}
