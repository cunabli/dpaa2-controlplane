//! Static disambiguation of portal refusals (mc-portal-backend design D9).
//!
//! On `/dev/dprc.N` an MC refusal comes back as a bare errno with no response frame,
//! and the kernel's own fences return the same errnos (`docs/findings/mc-response-surface.md`
//! §4.4). This module types each errno from static facts instead of guessing: the
//! command's allowlist row facts and the process capabilities read once at startup.
//! An errno no static fact settles is [`Refusal::Ambiguous`], carrying both candidates.

use std::io;

use dpaa2_hal::{McStatus, TransportRefusal};

// Linux errno values, `include/uapi/asm-generic/errno{,-base}.h` and `include/linux/errno.h`.
const EPERM: i32 = 1;
const ENOENT: i32 = 2;
const EIO: i32 = 5;
const ENXIO: i32 = 6;
const EBADF: i32 = 9;
const ENOMEM: i32 = 12;
const EACCES: i32 = 13;
const EFAULT: i32 = 14;
const EBUSY: i32 = 16;
const ENODEV: i32 = 19;
const ENOTTY: i32 = 25;
const ETIMEDOUT: i32 = 110;
const ENAVAIL: i32 = 119;
const ENOTSUPP: i32 = 524;

/// The `CAP_NET_ADMIN` bit in a capability set (`include/uapi/linux/capability.h`).
const CAP_NET_ADMIN: u32 = 12;

/// The capabilities this process holds, read once at startup and kept beside the
/// firmware-version witness for the life of the backend.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HeldCapabilities {
    /// Whether the effective set holds `CAP_NET_ADMIN`.
    pub net_admin: bool,
}

impl HeldCapabilities {
    /// Reads the effective capability set from `/proc/self/status`.
    ///
    /// # Errors
    /// Returns the read error, or [`io::ErrorKind::InvalidData`] when the file has no
    /// parseable `CapEff:` line.
    pub fn read() -> io::Result<Self> {
        let status = std::fs::read_to_string("/proc/self/status")?;
        Self::from_status(&status).ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::InvalidData,
                "/proc/self/status carries no parseable CapEff line",
            )
        })
    }

    /// Parses the hex `CapEff:` mask of a `/proc/<pid>/status` text.
    #[must_use]
    pub fn from_status(status: &str) -> Option<Self> {
        let hex = status
            .lines()
            .find_map(|line| line.strip_prefix("CapEff:"))?
            .trim();
        let mask = u64::from_str_radix(hex, 16).ok()?;
        Some(Self {
            net_admin: mask & (1 << CAP_NET_ADMIN) != 0,
        })
    }
}

/// The static facts of one command's kernel allowlist row, as the IR exports them.
/// Only constructible words reach the portal, and the allowlist sweep proves every
/// constructible word passes the kernel allowlist, so that fact needs no field.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RowFacts {
    /// The kernel checks `CAP_NET_ADMIN` before sending this command.
    pub cap_net_admin: bool,
}

/// A capability-requiring command refused before any ioctl, because the process
/// lacks `CAP_NET_ADMIN`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CapabilityMissing;

impl core::fmt::Display for CapabilityMissing {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str("the command needs CAP_NET_ADMIN, which this process does not hold")
    }
}

impl std::error::Error for CapabilityMissing {}

/// Runs `send` only when the process holds every capability `row` requires; otherwise
/// refuses with [`CapabilityMissing`] and `send` never runs, so no frame is sent.
///
/// # Errors
/// Returns [`CapabilityMissing`] for a `CAP_NET_ADMIN` row without the capability.
pub fn preflight<T>(
    row: RowFacts,
    caps: HeldCapabilities,
    send: impl FnOnce() -> T,
) -> Result<T, CapabilityMissing> {
    if row.cap_net_admin && !caps.net_admin {
        return Err(CapabilityMissing);
    }
    Ok(send())
}

/// A transport refusal: the kernel side failed, not the firmware.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Transport {
    /// `EBUSY`: the portal or the MC was busy; bounded-retry class.
    Busy,
    /// `ETIMEDOUT`: no answer in time; bounded-retry class.
    TimedOut,
    /// A kernel-side errno (device-node errors and the like), carried verbatim.
    Kernel(i32),
}

/// The typed refusal one errno yields under the static facts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    /// The firmware refused: `AuthError` or `NoPrivilege`.
    Firmware(McStatus),
    /// The kernel `CAP_NET_ADMIN` gate refused a command [`preflight`] should have
    /// stopped; reaching it means the preflight was bypassed.
    CapabilityGate,
    /// The transport refused.
    Transport(Transport),
    /// No static fact settles the errno. `firmware` is the status the kernel maps to it
    /// (`None` for an out-of-table status, which the kernel reports as `EINVAL`).
    Ambiguous {
        /// The firmware candidate.
        firmware: Option<McStatus>,
        /// The transport candidate.
        transport: Transport,
    },
}

/// Types the positive `errno` a failed portal ioctl returned for a command with
/// allowlist facts `row`, sent by a process holding `caps`.
#[must_use]
pub fn judge(errno: i32, row: RowFacts, caps: HeldCapabilities) -> Refusal {
    let ambiguous = |status| Refusal::Ambiguous {
        firmware: status,
        transport: Transport::Kernel(errno),
    };
    match errno {
        EACCES => Refusal::Firmware(McStatus::AuthError),
        EPERM if row.cap_net_admin && !caps.net_admin => Refusal::CapabilityGate,
        EPERM => Refusal::Firmware(McStatus::NoPrivilege),
        EBUSY => Refusal::Transport(Transport::Busy),
        ETIMEDOUT => Refusal::Transport(Transport::TimedOut),
        ENOENT | EBADF | EFAULT | ENOTTY => Refusal::Transport(Transport::Kernel(errno)),
        EIO => ambiguous(Some(McStatus::DmaError)),
        ENXIO => ambiguous(Some(McStatus::ConfigError)),
        ENAVAIL => ambiguous(Some(McStatus::NoResource)),
        ENOMEM => ambiguous(Some(McStatus::NoMemory)),
        ENOTSUPP => ambiguous(Some(McStatus::UnsupportedOp)),
        ENODEV => ambiguous(Some(McStatus::InvalidState)),
        _ => ambiguous(None),
    }
}

/// The positive errno a carried refusal stands for, so [`judge`] types it. hal names
/// `EACCES` `WhitelistDenied`; the errno goes back to [`judge`] so it is judged, not named.
/// An I/O error without an OS code never came from the ioctl and reads as errno 0, a
/// kernel-side refusal.
pub(crate) fn errno_of(refusal: &TransportRefusal) -> i32 {
    match refusal {
        TransportRefusal::WhitelistDenied => EACCES,
        TransportRefusal::Busy => EBUSY,
        TransportRefusal::TimedOut => ETIMEDOUT,
        TransportRefusal::Io(error) => error.raw_os_error().unwrap_or(0),
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use super::*;

    /// The kernel's answer to an out-of-table MC status.
    const EINVAL: i32 = 22;

    /// `DPRC_ASSIGN` in the IR whitelist: `cap_net_admin: true`.
    const CAP_ROW: RowFacts = RowFacts {
        cap_net_admin: true,
    };
    /// `DPSECI_GET_TX_QUEUE` in the IR whitelist: `cap_net_admin: false`.
    const PLAIN_ROW: RowFacts = RowFacts {
        cap_net_admin: false,
    };
    const HELD: HeldCapabilities = HeldCapabilities { net_admin: true };
    const LACKING: HeldCapabilities = HeldCapabilities { net_admin: false };

    #[test]
    fn firmware_authorization_keeps_its_firmware_identity() {
        for row in [CAP_ROW, PLAIN_ROW] {
            for caps in [HELD, LACKING] {
                assert_eq!(
                    judge(EACCES, row, caps),
                    Refusal::Firmware(McStatus::AuthError)
                );
            }
        }
    }

    #[test]
    fn missing_capability_is_refused_before_the_ioctl() {
        let sent = Cell::new(false);
        assert_eq!(
            preflight(CAP_ROW, LACKING, || sent.set(true)),
            Err(CapabilityMissing)
        );
        assert!(!sent.get(), "no frame is sent");
    }

    #[test]
    fn preflight_sends_when_the_capability_is_held_or_not_required() {
        for (row, caps) in [(CAP_ROW, HELD), (PLAIN_ROW, HELD), (PLAIN_ROW, LACKING)] {
            let sent = Cell::new(false);
            assert_eq!(preflight(row, caps, || sent.set(true)), Ok(()));
            assert!(sent.get());
        }
    }

    #[test]
    fn eperm_is_no_privilege_on_a_plain_row_or_with_the_capability_held() {
        for (row, caps) in [(PLAIN_ROW, HELD), (PLAIN_ROW, LACKING), (CAP_ROW, HELD)] {
            assert_eq!(
                judge(EPERM, row, caps),
                Refusal::Firmware(McStatus::NoPrivilege)
            );
        }
    }

    #[test]
    fn eperm_on_a_cap_row_without_the_capability_is_the_kernel_gate() {
        assert_eq!(judge(EPERM, CAP_ROW, LACKING), Refusal::CapabilityGate);
    }

    #[test]
    fn busy_and_timeout_are_transport() {
        assert_eq!(
            judge(EBUSY, PLAIN_ROW, HELD),
            Refusal::Transport(Transport::Busy)
        );
        assert_eq!(
            judge(ETIMEDOUT, PLAIN_ROW, HELD),
            Refusal::Transport(Transport::TimedOut)
        );
    }

    #[test]
    fn device_node_errors_are_transport() {
        for errno in [ENOENT, EBADF, EFAULT, ENOTTY] {
            assert_eq!(
                judge(errno, PLAIN_ROW, HELD),
                Refusal::Transport(Transport::Kernel(errno))
            );
        }
    }

    #[test]
    fn unsettled_errnos_carry_both_candidates() {
        for (errno, status) in [
            (EIO, Some(McStatus::DmaError)),
            (ENXIO, Some(McStatus::ConfigError)),
            (ENAVAIL, Some(McStatus::NoResource)),
            (ENOMEM, Some(McStatus::NoMemory)),
            (ENOTSUPP, Some(McStatus::UnsupportedOp)),
            (ENODEV, Some(McStatus::InvalidState)),
            (EINVAL, None),
            (75, None),
        ] {
            assert_eq!(
                judge(errno, PLAIN_ROW, HELD),
                Refusal::Ambiguous {
                    firmware: status,
                    transport: Transport::Kernel(errno),
                }
            );
        }
    }

    #[test]
    fn cap_eff_parses_the_net_admin_bit() {
        let status = |mask: &str| format!("Name:\tx\nCapPrm:\t0\nCapEff:\t{mask}\nCapBnd:\t0\n");
        assert_eq!(
            HeldCapabilities::from_status(&status("000001ffffffffff")),
            Some(HELD)
        );
        assert_eq!(
            HeldCapabilities::from_status(&status("0000000000001000")),
            Some(HELD)
        );
        assert_eq!(
            HeldCapabilities::from_status(&status("0000000000000000")),
            Some(LACKING)
        );
        assert_eq!(HeldCapabilities::from_status("Name:\tx\n"), None);
        assert_eq!(HeldCapabilities::from_status(&status("zz")), None);
    }

    #[test]
    fn cap_eff_reads_from_this_process() {
        HeldCapabilities::read().expect("/proc/self/status carries CapEff");
    }
}
