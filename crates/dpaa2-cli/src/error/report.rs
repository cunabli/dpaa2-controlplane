//! A failure as a report: one coded reason or several, and the exit it means
//! (nested-cli task 2.4; nested-cli design D7).

use std::collections::BTreeSet;
use std::fmt::{Debug, Display, Write as _};
use std::io::Write;

use dpaa2_api::contract::ActError;
use dpaa2_api::core::error::Error;
use dpaa2_api::intent::refuse::Refusal;

use super::exit::Exit;
use super::mapping::{Code, Coded, UNCLASSIFIED};
use super::refusal::{self, Detailed, Halted};
use crate::report::color::{self, Tone};
use crate::report::journal::{Act, Unwind, attempted};
use crate::report::table::{self, printable};
use crate::report::{self, Format, Report, Value};

/// One reason a command failed.
#[derive(serde::Serialize, Debug)]
pub struct Reason {
    code: Code,
    name: &'static str,
    detail: String,
    object: Option<String>,
    firmware_status: Option<u8>,
    /// What the run was doing when the failure happened, for a failure while acting.
    #[serde(skip_serializing_if = "Option::is_none")]
    step: Option<String>,
    /// The act that failed, for a failure while changing the board.
    #[serde(skip_serializing_if = "Option::is_none")]
    act: Option<Act>,
}

impl Reason {
    /// A reason with its `code` and `detail`, about no object and with no firmware status.
    #[must_use]
    pub fn new(code: Code, detail: impl Display) -> Self {
        Self {
            code,
            name: code.entry().title.as_str(),
            detail: detail.to_string(),
            object: None,
            firmware_status: None,
            step: None,
            act: None,
        }
    }

    /// The same reason under `code`, keeping its detail, object and firmware status.
    #[must_use]
    pub fn coded(self, code: Code) -> Self {
        Self {
            code,
            name: code.entry().title.as_str(),
            ..self
        }
    }

    /// The same reason under `code`, raised while the run was in the step `key`: the code's
    /// detail names the step in its `words` and carries the reason's own sentence. A summary,
    /// a whole sentence, is embedded with a lower-case first letter and no closing period.
    #[must_use]
    pub fn during(mut self, code: Code, key: &str, words: &str) -> Self {
        let mut reason = std::mem::take(&mut self.detail);
        if reason == self.code.entry().summary {
            if reason.ends_with('.') {
                reason.pop();
            }
            if let Some(first) = reason.get_mut(..1) {
                first.make_ascii_lowercase();
            }
        }
        let halted = Halted {
            step: words.to_owned(),
            reason,
        };
        let detail = match refusal::detailed(code, &halted) {
            Some((detail, _)) => detail,
            None => halted.reason,
        };
        Self {
            detail,
            step: Some(key.to_owned()),
            ..self.coded(code)
        }
    }

    /// The same reason, naming the act that failed, when there is one.
    #[must_use]
    pub fn attempting(self, act: Option<Act>) -> Self {
        Self { act, ..self }
    }

    /// The reason of a failed act's `error`, naming the act it was attempting under the root
    /// container `root`, when the library names one.
    #[must_use]
    pub fn of_act(error: &ActError, root: &str) -> Self {
        Self::from(&error.cause).attempting(error.act.as_ref().map(|act| attempted(act, root)))
    }

    /// The same reason, about `object`.
    #[must_use]
    pub fn about(self, object: impl Display) -> Self {
        Self {
            object: Some(object.to_string()),
            ..self
        }
    }
}

/// A library error is one reason in its catalogue words: the detail filled from its values, or
/// its code's summary. Only a variant this build has no code for keeps the library's own words.
impl From<&Error> for Reason {
    fn from(error: &Error) -> Self {
        // A verb that stopped after its create landed reads as the cause that stopped it.
        if let Error::Stopped(failure) = error {
            return Self::from(&failure.cause);
        }
        let code = error.code();
        let mut reason = match error {
            Error::SeatCeilingExceeded(refusal) => Self::of(code, refusal),
            Error::ShrinkBelowDraw(refusal) => Self::of(code, refusal),
            Error::SwitchPortOverflow(overflow) => Self::of(code, overflow),
            Error::DemuxIllegalEdge(edge) => Self::of(code, edge),
            Error::DemuxInterfaceOverflow(overflow) => Self::of(code, overflow),
            Error::DeadOption(refusal) => Self::of(code, refusal),
            Error::ContainerDenied { attribution, .. } => Self::of(code, attribution),
            _ if code == UNCLASSIFIED => Self::new(code, error),
            _ => Self::of(code, error),
        };
        match error {
            Error::ContainerDenied { label, .. } => reason.object = Some(label.to_string()),
            Error::KernelBind { dprc, .. } => reason.object = Some(dprc.to_string()),
            Error::McStatus { status }
            | Error::PortalAmbiguous {
                status: Some(status),
                ..
            } => reason.firmware_status = Some(*status),
            _ => {}
        }
        reason
    }
}

/// An intent refusal is one reason, in its catalogue detail; a variant this build does not
/// know reports its code's summary.
impl From<&Refusal> for Reason {
    fn from(refusal: &Refusal) -> Self {
        Self::of(refusal.code(), refusal)
    }
}

impl Reason {
    /// The reason `code` gives `failure`: its catalogue detail filled from the failure's
    /// values, about the object its row names; the code's summary when there is no detail.
    #[must_use]
    pub fn of(code: Code, failure: &impl Detailed) -> Self {
        match refusal::detailed(code, failure) {
            Some((detail, object)) => Self {
                object,
                ..Self::new(code, detail)
            },
            None => Self::new(code, &code.entry().summary),
        }
    }
}

/// The object a refused act left on the board, as an error report carries it: its document,
/// and its table form (object-mutations design D2).
pub(crate) trait Standing: Debug {
    /// The JSON document of the object.
    fn document(&self) -> serde_json::Value;

    /// Appends the table form of the object, colored when `color` is on.
    fn table(&self, color: bool, out: &mut String);
}

/// Why a command failed: one reason or more, never none; a run that failed while acting also
/// says what it undid and what remains, and a refused object verb the object as it stands.
#[derive(serde::Serialize, Debug)]
pub struct ErrorReport {
    errors: Vec<Reason>,
    #[serde(flatten, skip_serializing_if = "Option::is_none")]
    unwind: Option<Unwind>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "standing_document"
    )]
    standing: Option<Box<dyn Standing>>,
}

// `skip_serializing_if` leaves only a present object to write.
#[allow(clippy::ref_option)] // serde hands the field as it is declared
fn standing_document<S: serde::Serializer>(
    standing: &Option<Box<dyn Standing>>,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    serde::Serialize::serialize(
        &standing.as_ref().map(|object| object.document()),
        serializer,
    )
}

impl ErrorReport {
    /// The report of `reasons`, or none when there is no reason.
    pub fn new(reasons: impl IntoIterator<Item = Reason>) -> Option<Self> {
        let errors: Vec<Reason> = reasons.into_iter().collect();
        (!errors.is_empty()).then_some(Self {
            errors,
            unwind: None,
            standing: None,
        })
    }

    /// The same report, carrying `object` as the board holds it after the act.
    #[must_use]
    pub(crate) fn standing(mut self, object: Box<dyn Standing>) -> Self {
        self.standing = Some(object);
        self
    }
}

impl From<Reason> for ErrorReport {
    fn from(reason: Reason) -> Self {
        Self {
            errors: vec![reason],
            unwind: None,
            standing: None,
        }
    }
}

impl From<&Error> for ErrorReport {
    fn from(error: &Error) -> Self {
        Self {
            errors: vec![Reason::from(error)],
            unwind: None,
            standing: None,
        }
    }
}

/// The table form is one block per reason: `error[CODE]: name: detail`, then the object and
/// the act that failed, if any, one level in; then the `undone` and `remains` sections of a run
/// that acted, and the object as it stands after a refused object verb. The `error[CODE]`
/// prefix is red and bold when `color` is on.
///
/// `error-line = "error[" code "]: " name ": " detail LF`
impl Report for ErrorReport {
    const KIND: &'static str = "error";
    const SCHEMA_VERSION: u32 = 1;

    fn table(&self, color: bool, out: &mut String) {
        for reason in &self.errors {
            let prefix = color::paint(
                &format!("error[{}]", reason.code),
                Tone::Bad.style().bold(),
                color,
            );
            let detail = printable(&reason.detail);
            let _ = writeln!(out, "{prefix}: {}: {detail}", reason.name);
            if let Some(object) = &reason.object {
                table::line(out, 1, "object", object, Tone::Plain, color);
            }
            if let Some(act) = &reason.act {
                let mut words = format!("{} {}", act.action.cell(), act.object.cell());
                if let Some(peer) = &act.peer.0 {
                    let _ = write!(words, " peer {}", peer.cell());
                }
                if let Some(container) = &act.r#in.0 {
                    let _ = write!(words, " in {}", container.cell());
                }
                table::line(out, 1, "act", &words, Tone::Plain, color);
            }
        }
        if let Some(unwind) = &self.unwind {
            unwind.write(color, out);
        }
        // The object is drawn one level in under its key, as the JSON form nests it.
        if let Some(standing) = &self.standing {
            table::heading(out, 0, "standing");
            let mut object = String::new();
            standing.table(color, &mut object);
            for line in object.lines() {
                let _ = writeln!(out, "  {line}");
            }
        }
    }
}

/// What a command's run gives when it fails: the report, and the exit it means.
#[derive(Debug)]
pub struct Failure {
    report: ErrorReport,
    exit: Exit,
}

impl Failure {
    /// A failure before the command acted: the board is unchanged.
    #[must_use]
    pub fn refused(report: ErrorReport) -> Self {
        Self {
            report,
            exit: Exit::Refused,
        }
    }

    /// The failure of an intent refused before acting: one reason per refusal, in set order,
    /// or none when the set is empty.
    #[must_use]
    pub fn from_refusals(refusals: &BTreeSet<Refusal>) -> Option<Self> {
        ErrorReport::new(refusals.iter().map(Reason::from)).map(Self::refused)
    }

    /// A failure while the command acted on the board.
    #[must_use]
    pub fn while_acting(report: ErrorReport) -> Self {
        Self {
            report,
            exit: Exit::Failed,
        }
    }

    /// The same failure after the run acted: it says what was undone and what remains.
    #[must_use]
    pub fn acted(mut self, unwind: Unwind) -> Self {
        self.report.unwind = Some(unwind);
        self.exit = Exit::Failed;
        self
    }

    /// The same failure, raised after the command acted: the board may have changed.
    #[must_use]
    pub(crate) fn after_act(mut self) -> Self {
        self.exit = Exit::Failed;
        self
    }

    /// Whether the failure is the one reason `code`.
    pub(crate) fn is(&self, code: Code) -> bool {
        matches!(self.report.errors.as_slice(), [reason] if reason.code == code)
    }

    /// Writes the report, in JSON on `stdout` or as a table on `stderr` colored when `color` is
    /// on, and gives the failure's exit.
    pub fn write<'a>(
        self,
        format: Format,
        color: bool,
        stdout: &'a mut dyn Write,
        stderr: &'a mut dyn Write,
    ) -> Exit {
        let stream = match format {
            Format::Json => stdout,
            Format::Table => stderr,
        };
        // A closed stream is ignored; the exit still says it.
        let _ = report::write(&self.report, format, color, stream);
        self.exit
    }
}

/// A library error stops a command before it acts, unless the command says otherwise.
impl From<Error> for Failure {
    fn from(error: Error) -> Self {
        Self::refused(ErrorReport::from(&error))
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use dpaa2_api::core::error::{ERROR_VARIANTS, Error};
    use dpaa2_api::core::family::Family;
    use dpaa2_api::core::model::{DpniId, DprcId, Endpoint, MacAddr, ObjectRef};
    use dpaa2_api::families::dpdmux::{IllegalEdge, InterfaceOverflow};
    use dpaa2_api::families::dpio::{SeatCeilingExceeded, SeatRegime};
    use dpaa2_api::families::dpni::Unrepresentable;
    use dpaa2_api::families::pool_lifecycle::{PoolFamily, RawDriver, RawLabel, ShrinkBelowDraw};
    use dpaa2_api::families::verbs::VerbFailure;
    use dpaa2_api::families::{dpseci, dpsw};
    use dpaa2_api::intent::compiled::BindingRegime;
    use dpaa2_api::plan::dprc::{Attribution, OptionBit};
    use dpaa2_api::plan::dpsw::PortOverflow;
    use dpaa2_api::plan::rollback_exec::FailureDisposition;

    use super::{ErrorReport, Failure, Reason};
    use crate::error::exit::Exit;
    use crate::error::mapping::Coded;
    use crate::report::color::{only_basic_styles, strip};
    use crate::report::{Format, write};

    fn two() -> ErrorReport {
        let denied = Error::ContainerDenied {
            label: "router".into(),
            attribution: Attribution::LockGate,
        };
        let status = Error::McStatus { status: 0x4 };
        ErrorReport::new([Reason::from(&denied), Reason::from(&status)]).unwrap()
    }

    fn written(report: &ErrorReport, format: Format, color: bool) -> String {
        let mut out = Vec::new();
        write(report, format, color, &mut out).unwrap();
        String::from_utf8(out).unwrap()
    }

    #[test]
    fn each_reason_is_one_block_and_one_entry() {
        let report = two();
        let expected = "error[E0406]: container-locked: A container is locked, so creating, \
             destroying and assigning objects in it are refused.\n  object: router\n\
             error[E0400]: firmware-refused: The board's Management Complex refused a command \
             with a status.\n";
        assert_eq!(written(&report, Format::Table, false), expected);
        let document: serde_json::Value =
            serde_json::from_str(&written(&report, Format::Json, false)).unwrap();
        assert_eq!(document["kind"], "error");
        assert_eq!(document["schema_version"], 1);
        assert_eq!(document.as_object().unwrap().len(), 3);
        assert_eq!(
            document["errors"][1],
            serde_json::json!({
                "code": "E0400",
                "name": "firmware-refused",
                "detail": "The board's Management Complex refused a command with a status.",
                "object": null,
                "firmware_status": 4,
            })
        );
        assert_eq!(document["errors"][0]["object"], "router");
        assert_eq!(
            document["errors"][0]["firmware_status"],
            serde_json::Value::Null
        );
    }

    /// One sample of every library error, with the sentence it reads as: a filled detail, or
    /// none for its code's summary.
    #[allow(clippy::too_many_lines)] // one literal per variant
    fn library_samples() -> Vec<(Error, Option<&'static str>)> {
        let denied = |attribution| Error::ContainerDenied {
            label: "router".into(),
            attribution,
        };
        vec![
            (
                Error::Backend("udevadm trigger for eth1 did not succeed".into()),
                Some("the command failed: udevadm trigger for eth1 did not succeed"),
            ),
            (Error::Parse("no object id in `dpni`".into()), None),
            (
                Error::Config("port eth0 names tenant router, which is not declared".into()),
                Some("port eth0 names tenant router, which is not declared"),
            ),
            (Error::McStatus { status: 0x4 }, None),
            (
                Error::RestoolGuard {
                    detail: "dpni.3 cannot be destroyed because it is bound to driver x".into(),
                },
                Some(
                    "the backend refused it by its own check: dpni.3 cannot be destroyed \
                     because it is bound to driver x",
                ),
            ),
            (
                Error::PortalBusy {
                    attempts: 5,
                    detail: "open() failed : Invalid argument".into(),
                },
                Some("the portal was still busy after 5 attempts"),
            ),
            (
                Error::PortalAmbiguous {
                    errno: 119,
                    status: Some(0x4),
                },
                None,
            ),
            (
                Error::NotCarried {
                    method: "wire destroy",
                },
                None,
            ),
            (
                Error::Io(std::io::Error::from_raw_os_error(13)),
                Some("the host refused the read or write: Permission denied"),
            ),
            (
                Error::KernelBind {
                    dprc: DprcId::new(2),
                    path: "/sys/bus/fsl-mc/devices/dprc.2/driver_override".into(),
                    source: std::io::Error::from_raw_os_error(2),
                },
                Some("the host refused the read or write: No such file or directory"),
            ),
            (Error::DpswRefusal(dpsw::Refusal::UnbindableCfg), None),
            (
                Error::DpseciRefusal(dpseci::Refusal::QueueCountOutOfRange),
                None,
            ),
            (
                Error::DeadOption(Unrepresentable::NumRxTcs.refuse()),
                Some("option num_rx_tcs cannot be set when a network interface is created."),
            ),
            (
                Error::SeatCeilingExceeded(SeatCeilingExceeded {
                    regime: SeatRegime::KernelSeat,
                    count: 8,
                    ceiling: 8,
                }),
                Some(
                    "the kernel dpio seats hold 8, at their ceiling of 8, so one more cannot \
                     be created",
                ),
            ),
            (
                Error::ShrinkBelowDraw(ShrinkBelowDraw {
                    family: PoolFamily::Dpbp,
                    requirement: 2,
                    drawn: 3,
                }),
                Some(
                    "the intent needs 2 dpbp, but live consumers hold 3, and the tool removes \
                     only free ones",
                ),
            ),
            (
                Error::SwitchPortOverflow(PortOverflow {
                    num_ifs: 4,
                    offending: [4, 5].into(),
                }),
                Some(
                    "the switch was created with 4 interfaces, numbered from 0, and that count \
                     cannot change; asked for: 4, 5",
                ),
            ),
            (
                Error::DemuxIllegalEdge(IllegalEdge {
                    interface: 0,
                    peer: ObjectRef::new(Family::Dpni, 3),
                }),
                Some(
                    "demux interface 0 would connect to dpni.3, but interface 0 takes only a \
                     dpmac and the others only a dpni.",
                ),
            ),
            (
                Error::DemuxInterfaceOverflow(InterfaceOverflow {
                    num_ifs: 2,
                    interface: 3,
                }),
                Some(
                    "the demux was created with 2 downlinks, numbered from 1 after its uplink, \
                     interface 0, and that count cannot change; asked for: 3",
                ),
            ),
            (
                denied(Attribution::PermissionGap {
                    bit: OptionBit::Spawn,
                }),
                Some("the container lacks the spawn permission"),
            ),
            (
                denied(Attribution::RestoolClientGuard {
                    detail: "dprc.2 cannot be moved while plugged".into(),
                }),
                Some(
                    "the backend refused it by its own check: dprc.2 cannot be moved while plugged",
                ),
            ),
            (denied(Attribution::LockGate), None),
            (
                Error::InterfaceNotBound {
                    dpni: DpniId::new(3),
                },
                Some("the kernel driver did not take dpni.3"),
            ),
            (
                Error::InterfaceBindDeferred {
                    dpni: DpniId::new(3),
                    missing: vec![Family::Dpcon, Family::Dpio],
                },
                Some(
                    "the kernel driver did not take dpni.3: its container has no free dpcon, dpio",
                ),
            ),
            (
                Error::StillBound {
                    object: ObjectRef::new(Family::Dpni, 3),
                    driver: RawDriver::from("fsl_dpaa2_eth"),
                },
                Some("dpni.3 is still held by fsl_dpaa2_eth after the unbind"),
            ),
            (
                Error::MacNotTaken {
                    dpni: DpniId::new(3),
                    asked: MacAddr::new([0, 0, 0x5e, 0, 0x53, 7]),
                    read: MacAddr::new([0, 0, 0x5e, 0, 0x53, 1]),
                },
                Some(
                    "dpni.3 still reads MAC 00:00:5e:00:53:01; the board accepted \
                     00:00:5e:00:53:07 and did not apply it",
                ),
            ),
            (
                Error::LabelNotTaken {
                    object: ObjectRef::new(Family::Dpni, 3),
                    asked: "lan1".into(),
                    read: RawLabel::from("wan0"),
                },
                Some(
                    "dpni.3 still reads its label as wan0; the board accepted lan1 and did not apply it",
                ),
            ),
            (
                Error::PlacementNotTaken {
                    object: ObjectRef::new(Family::Dpbp, 5),
                    container: DprcId::new(2),
                    plugged: false,
                },
                Some(
                    "dpbp.5 still reads held in dprc.2, plugged no; the board accepted the \
                     change and did not apply it",
                ),
            ),
            (
                Error::ConnectionNotTaken {
                    object: Endpoint::new(ObjectRef::new(Family::Dpni, 3), None),
                    asked: ObjectRef::new(Family::Dpmac, 8),
                },
                Some(
                    "dpni.3 is not connected to dpmac.8; the board accepted the connect and did \
                     not apply it",
                ),
            ),
            (
                Error::StillConnected {
                    object: Endpoint::new(ObjectRef::new(Family::Dpni, 3), None),
                    peer: ObjectRef::new(Family::Dpmac, 8),
                },
                Some("dpni.3 is still connected to dpmac.8 after the disconnect"),
            ),
            (
                Error::EdgeDestroyOnly {
                    object: Endpoint::new(ObjectRef::new(Family::Dpdmux, 0), Some(1)),
                    peer: ObjectRef::new(Family::Dpni, 3),
                },
                Some(
                    "dpdmux.0.1 is connected to dpni.3, and the firmware cannot break a \
                     connection between a demux and a network interface; destroy dpni.3 or the \
                     demux to remove it",
                ),
            ),
            (
                Error::DriverNotTaken {
                    dprc: DprcId::new(2),
                    asked: BindingRegime::VfioConsumer,
                },
                Some(
                    "dprc.2 is not bound to vfio-fsl-mc; the kernel accepted the bind and did not \
                     apply it",
                ),
            ),
            (
                Error::DriverOverrideNotTaken {
                    dprc: DprcId::new(2),
                    asked: BindingRegime::VfioConsumer,
                },
                Some("dprc.2 does not read the driver override vfio-fsl-mc after it was set"),
            ),
            (
                Error::SingleObjectExists {
                    object: ObjectRef::new(Family::Dprtc, 0),
                },
                Some("the board holds one dprtc and dprtc.0 exists"),
            ),
            (
                Error::DriverTakesNoNewObject {
                    served: ObjectRef::new(Family::Dpseci, 1),
                },
                Some(
                    "the kernel's driver holds dpseci.1 and takes no other dpseci until reboot; \
                     leave the object unplugged, or use a container the kernel does not serve",
                ),
            ),
            (
                Error::PriorityCountsDiffer {
                    object: ObjectRef::new(Family::Dpci, 0),
                    priorities: 1,
                    peer: ObjectRef::new(Family::Dpci, 1),
                    peer_priorities: 2,
                },
                Some(
                    "the priority level count of dpci.0 is 1 and of dpci.1 is 2; the two ends \
                     of a connection must match",
                ),
            ),
            (
                Error::ConnectedToItself {
                    object: ObjectRef::new(Family::Dpci, 0),
                },
                Some(
                    "dpci.0 was named as both ends of the connection; a connection joins two \
                     different communication interfaces",
                ),
            ),
            (
                Error::Stopped(Box::new(VerbFailure {
                    act: Box::new(dpaa2_api::contract::Act::Command(
                        dpaa2_api::contract::Primitive::Rescan,
                    )),
                    created: Some(ObjectRef::new(Family::Dpbp, 7)),
                    landed: Vec::new(),
                    cause: Error::Backend("set-label failed".into()),
                })),
                Some("the command failed: set-label failed"),
            ),
        ]
    }

    // Every library error reads in its catalogue words, never the library's (nested-cli task
    // 6.3.1).
    #[test]
    fn every_library_error_reads_its_catalogue_sentence() {
        let samples = library_samples();
        let names: BTreeSet<&str> = samples.iter().map(|(error, _)| error.name()).collect();
        assert_eq!(names, BTreeSet::from(ERROR_VARIANTS));
        for (error, filled) in &samples {
            let reason = Reason::from(error);
            let expected = filled.unwrap_or(error.code().entry().summary.as_str());
            assert_eq!(reason.detail, expected, "{}", error.name());
            assert_ne!(reason.detail, error.to_string(), "{}", error.name());
        }
    }

    // A summary loses its capital and period inside the detail; a detail passes unchanged
    // (nested-cli task 6.3.4).
    #[test]
    fn a_reason_during_a_step_embeds_its_sentence() {
        let aborted = FailureDisposition::Aborted { prefix: Vec::new() }.code();
        let summary = Reason::from(&Error::McStatus { status: 0x4 }).during(
            aborted,
            "pool-grow",
            "growing the pools",
        );
        assert_eq!(
            summary.detail,
            "while growing the pools: the board's Management Complex refused a command with a \
             status"
        );
        assert_eq!(summary.code, aborted);
        assert_eq!(summary.step.as_deref(), Some("pool-grow"));
        assert_eq!(summary.firmware_status, Some(4));
        let detail = Reason::from(&Error::Backend("udevadm did not succeed".into())).during(
            aborted,
            "ports",
            "setting up the ports",
        );
        assert_eq!(
            detail.detail,
            "while setting up the ports: the command failed: udevadm did not succeed"
        );
    }

    #[test]
    fn a_report_needs_a_reason() {
        assert!(ErrorReport::new([]).is_none());
    }

    #[test]
    fn color_paints_only_the_prefix_red_and_bold() {
        let report = two();
        let plain = written(&report, Format::Table, false);
        let colored = written(&report, Format::Table, true);
        assert!(
            colored.starts_with("\x1b[1m\x1b[31merror[E0406]\x1b[0m: "),
            "{colored:?}"
        );
        assert!(only_basic_styles(&colored), "{colored:?}");
        assert_eq!(strip(&colored), plain);
        assert!(
            plain
                .bytes()
                .all(|b| b == b'\n' || (b' '..=b'~').contains(&b)),
            "{plain:?}"
        );
    }

    #[test]
    fn a_library_error_is_refused_before_acting() {
        let error = Error::PortalAmbiguous {
            errno: 12,
            status: None,
        };
        let code = error.code();
        let failure = Failure::from(error);
        assert_eq!(failure.exit, Exit::Refused);
        assert_eq!(failure.report.errors[0].code, code);
        assert_eq!(failure.report.errors[0].firmware_status, None);
        let acting = Failure::while_acting(failure.report);
        assert_eq!(acting.exit, Exit::Failed);
    }
}
