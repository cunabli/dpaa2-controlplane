//! A failure as a report: one coded reason or several, and the exit it means
//! (nested-cli task 2.4; nested-cli design D7).

use std::collections::BTreeSet;
use std::fmt::{Display, Write as _};
use std::io::Write;

use dpaa2_api::core::error::Error;
use dpaa2_api::intent::refuse::Refusal;

use super::exit::Exit;
use super::mapping::{Code, Coded};
use super::refusal::{self, Detailed};
use crate::report::color::{self, Tone};
use crate::report::journal::Unwind;
use crate::report::table::{self, printable};
use crate::report::{self, Format, Report};

/// One reason a command failed.
#[derive(serde::Serialize, Debug)]
pub struct Reason {
    code: Code,
    name: &'static str,
    detail: String,
    object: Option<String>,
    firmware_status: Option<u8>,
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

    /// The same reason, about `object`.
    #[must_use]
    pub fn about(self, object: impl Display) -> Self {
        Self {
            object: Some(object.to_string()),
            ..self
        }
    }
}

/// A library error is one reason: a refusal it wraps in its catalogue detail, any other error
/// in the library's own words.
impl From<&Error> for Reason {
    fn from(error: &Error) -> Self {
        let code = error.code();
        let mut reason = match error {
            Error::SeatCeilingExceeded(refusal) => Self::of(code, refusal),
            Error::ShrinkBelowDraw(refusal) => Self::of(code, refusal),
            Error::SwitchPortOverflow(overflow) => Self::of(code, overflow),
            Error::DeadOption(refusal) => Self::of(code, refusal),
            Error::KernelBind { .. } => Self::of(code, error),
            _ => Self::new(code, error),
        };
        match error {
            Error::ContainerDenied { label, .. } => reason.object = Some(label.to_string()),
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

/// Why a command failed: one reason or more, never none; a run that failed while acting also
/// says what it undid and what remains.
#[derive(serde::Serialize, Debug)]
pub struct ErrorReport {
    errors: Vec<Reason>,
    #[serde(flatten, skip_serializing_if = "Option::is_none")]
    unwind: Option<Unwind>,
}

impl ErrorReport {
    /// The report of `reasons`, or none when there is no reason.
    pub fn new(reasons: impl IntoIterator<Item = Reason>) -> Option<Self> {
        let errors: Vec<Reason> = reasons.into_iter().collect();
        (!errors.is_empty()).then_some(Self {
            errors,
            unwind: None,
        })
    }
}

impl From<Reason> for ErrorReport {
    fn from(reason: Reason) -> Self {
        Self {
            errors: vec![reason],
            unwind: None,
        }
    }
}

impl From<&Error> for ErrorReport {
    fn from(error: &Error) -> Self {
        Self {
            errors: vec![Reason::from(error)],
            unwind: None,
        }
    }
}

/// The table form is one block per reason: `error[CODE]: name: detail`, then the object, if
/// any, one level in; then the `undone` and `remains` sections of a run that acted. The
/// `error[CODE]` prefix is red and bold when `color` is on.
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
        }
        if let Some(unwind) = &self.unwind {
            unwind.write(color, out);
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
    use dpaa2_api::core::error::Error;
    use dpaa2_api::plan::dprc::Attribution;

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
        let expected = format!(
            "error[E0406]: container-locked: backend failure: the child DPRC for `router` was \
             denied: {}\n  object: router\n\
             error[E0400]: firmware-refused: MC command refused with status 0x04\n",
            Attribution::LockGate
        );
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
                "detail": "MC command refused with status 0x04",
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
