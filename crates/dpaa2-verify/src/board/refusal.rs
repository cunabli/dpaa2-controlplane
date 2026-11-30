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

use super::capture::PortalStep;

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
