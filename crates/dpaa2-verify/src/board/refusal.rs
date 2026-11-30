//! The refusal differential (tier-c-families design D6): one tapped refused frame pair
//! against the status the engine infers from its errno. The inference is re-derived
//! here through `judge`, never read from a record, and is checked against the tap,
//! never trusted.
//!
//! The copy-back rule: the sender writes READY (0x1) in the command's STATUS byte
//! (header byte 2), and on a refusal the kernel skips `copy_to_user`, so a response
//! byte-equal to its command is a bare echo with no status witness
//! (`docs/findings/mc-response-surface.md` §4.4). A response that differs carries the
//! firmware-written STATUS byte; one that differs yet still reads READY is neither and
//! is refused as malformed.

use dpaa2_hal::{Capabilities, McStatus};
use dpaa2_mc::portal_judgment::{HeldCapabilities, Refusal, judge};

use super::adapter::{ExpectedStatus, RefusalProbe};
use super::capture::{Corpus, PortalStep};

/// The command header's STATUS byte offset (DPAA2 manual §5.5, Table 2).
const STATUS: usize = 2;

/// The verdict on one tapped refusal. Every refused pair lands in exactly one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RefusalVerdict {
    /// The tap carries a firmware-written status the inference admits.
    Agreed {
        /// The status the tap witnessed.
        witnessed: McStatus,
        /// The engine's inference from the errno.
        inferred: Refusal,
    },
    /// The tap carries a status the inference does not admit: the inference failed,
    /// whatever the errno says.
    InferenceFailed {
        /// The status the tap witnessed.
        witnessed: McStatus,
        /// The engine's inference from the errno.
        inferred: Refusal,
    },
    /// The response is a bare echo, so no status-to-errno judgment is possible; a
    /// sitting banks the mapping as a finding with its raw frames.
    Unwitnessed {
        /// The errno the kernel returned.
        errno: i32,
        /// The engine's inference from the errno.
        inferred: Refusal,
    },
}

/// Whether `inferred` names `status` among its firmware candidates. A transport or
/// capability-gate reading names none; an out-of-table candidate admits any status
/// outside the known vocabulary except completion (0x0).
fn admits(inferred: Refusal, status: McStatus) -> bool {
    match inferred {
        Refusal::Firmware(s)
        | Refusal::Ambiguous {
            firmware: Some(s), ..
        } => s == status,
        Refusal::Ambiguous { firmware: None, .. } => {
            matches!(status, McStatus::Unknown(code) if code != 0)
        }
        Refusal::CapabilityGate | Refusal::Transport(_) => false,
    }
}

/// Referees one tapped refused `step` sent for a command requiring `required` by a
/// process holding `caps`.
///
/// # Errors
///
/// Returns an error for a step the ioctl answered, a frame that is not 64 bytes, or a
/// response that differs from its command yet still reads READY.
pub fn referee_refusal(
    step: &PortalStep,
    required: Capabilities,
    caps: HeldCapabilities,
) -> Result<RefusalVerdict, String> {
    let errno = step
        .refusal()
        .ok_or_else(|| format!("ret {} is no refusal", step.ret))?;
    if step.cmd.len() != 64 || step.rsp.len() != 64 {
        return Err("frame is not 64 bytes".to_owned());
    }
    let inferred = judge(errno, required, caps);
    if step.rsp == step.cmd {
        return Ok(RefusalVerdict::Unwitnessed { errno, inferred });
    }
    let witnessed = McStatus::from_code(step.rsp[STATUS]);
    if witnessed == McStatus::Ready {
        return Err("response differs from its command yet still reads READY".to_owned());
    }
    Ok(if admits(inferred, witnessed) {
        RefusalVerdict::Agreed {
            witnessed,
            inferred,
        }
    } else {
        RefusalVerdict::InferenceFailed {
            witnessed,
            inferred,
        }
    })
}

/// The tap verdict on one declared refusal probe's bracket (tier-c-families design D6;
/// ruling R-7.1-1 on bead dpaa2-controlplane-lvt1.16).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProbeVerdict {
    /// The refused pair, refereed: a pass only when the inference agrees with a witnessed
    /// status equal to the declared one.
    Refereed {
        /// The CUE-declared status.
        expected: McStatus,
        /// The referee's verdict on the pair.
        verdict: RefusalVerdict,
    },
    /// The probe was answered where the declaration expects a refusal.
    Answered {
        /// The CUE-declared status.
        expected: McStatus,
    },
    /// The module-linked unknown: the tapped return and STATUS byte, banked with no pass
    /// or fail.
    Banked {
        /// The value the ioctl returned.
        ret: i64,
        /// The response's STATUS byte.
        status: u8,
    },
}

impl ProbeVerdict {
    /// Whether the probe passed; `None` for a banked unknown.
    #[must_use]
    pub fn pass(&self) -> Option<bool> {
        match self {
            Self::Refereed {
                expected,
                verdict: RefusalVerdict::Agreed { witnessed, .. },
            } => Some(witnessed == expected),
            Self::Refereed { .. } | Self::Answered { .. } => Some(false),
            Self::Banked { .. } => None,
        }
    }
}

/// Referees one declared `probe` over the corpus its tap bracket banked: the one step
/// carrying the probe's catalogue word against the declared status, through
/// [`referee_refusal`].
///
/// # Errors
///
/// Returns an error when the bracket holds no step or several with the probe's word, or
/// when [`referee_refusal`] refuses the step.
pub fn referee_probe(
    probe: &RefusalProbe,
    bracket: &Corpus,
    required: Capabilities,
    caps: HeldCapabilities,
) -> Result<ProbeVerdict, String> {
    let mut hits = bracket.steps.iter().filter(|s| s.cmd_id == probe.word);
    let (Some(step), None) = (hits.next(), hits.next()) else {
        return Err(format!(
            "probe {}: the bracket holds no single {:#06x} frame",
            probe.id, probe.word
        ));
    };
    match probe.expected {
        ExpectedStatus::Unknown => Ok(ProbeVerdict::Banked {
            ret: step.ret,
            status: *step
                .rsp
                .get(STATUS)
                .ok_or_else(|| format!("probe {}: response has no STATUS byte", probe.id))?,
        }),
        ExpectedStatus::Status(expected) if step.refusal().is_none() => {
            Ok(ProbeVerdict::Answered { expected })
        }
        ExpectedStatus::Status(expected) => referee_refusal(step, required, caps)
            .map(|verdict| ProbeVerdict::Refereed { expected, verdict }),
    }
}
