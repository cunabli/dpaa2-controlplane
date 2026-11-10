//! The MC-portal ioctl transport: the `/dev/dprc.N` MC-command primitive
//! (ADR-0021).
//!
//! This is the workspace's single unsafe module (ADR-0018). It encodes a
//! 64-byte MC command, sends it through the fsl-mc-uapi `RESTOOL_SEND_MC_COMMAND`
//! ioctl, and hands the answered frame back as a [`Carrier`] — nothing more.
//! Command frames are only mintable inside this crate, from the sealed
//! per-family verbs (mc-portal-backend design D12; descriptor IR allowlist,
//! ADR-0026), so a command outside the vocabulary is unrepresentable by
//! construction, never forbidden by review.
//!
//! Policy stays out (ADR-0018): a transport refusal on the ioctl is the typed
//! [`TransportRefusal`] (ADR-0004 §6), and a device-node error at open is the
//! `io::Error` of [`McPortal::open`]; the MC's own status is split by the
//! [`crate::Handle`] that sent the frame. Retry, tolerance, and error mapping
//! belong to `dpaa2-mc`.

use std::fs::{File, OpenOptions};
use std::io;
use std::os::fd::AsRawFd;
use std::path::Path;

use crate::core::frame::{FRAME_LEN, Frame, ResponseFrame};
pub use crate::core::frame::{McStatus, Token};
use crate::core::handle::Carrier;

/// The `RESTOOL_SEND_MC_COMMAND` ioctl request (`restool/common/fsl_mc_ioctl.h`:47,
/// the request restool sends to a `/dev/dprc.N` node — the legacy `0x4` goes only
/// to `/dev/mc_restool`, `restool/common/fsl_mc_sys.c`:81). `_IOWR('R', 0xE0,
/// struct mc_command)` over the 64-byte command.
///
/// Public so the passive capture tap (`dpaa2-verify`, dpsw-typestate D7)
/// filters on the one request value without mirroring it — its single
/// source of truth.
pub const SEND_MC_COMMAND: libc::c_ulong = ioc(IOC_READ | IOC_WRITE, b'R', 0xE0, FRAME_LEN);

const IOC_READ: libc::c_ulong = 2;
const IOC_WRITE: libc::c_ulong = 1;

/// The asm-generic `_IOC(dir, type, nr, size)` encoding, matching `linux/ioctl.h`
/// (size field 14 bits at shift 16, dir 2 bits at shift 30).
const fn ioc(dir: libc::c_ulong, ty: u8, nr: u8, size: usize) -> libc::c_ulong {
    (dir << 30)
        | ((size as libc::c_ulong) << 16)
        | ((ty as libc::c_ulong) << 8)
        | (nr as libc::c_ulong)
}

/// A family's API version from its `GET_API_VERSION` response.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ApiVersion {
    /// Major version.
    pub major: u16,
    /// Minor version.
    pub minor: u16,
}

impl ApiVersion {
    /// Decode `struct dpseci_rsp_get_api_version`, the layout every family's
    /// `*_rsp_get_api_version` shares: le16 major at params 0, minor at 2
    /// (`restool/mc_v10/fsl_dpseci_cmd.h`).
    pub(crate) fn from_response(frame: &ResponseFrame) -> Self {
        Self {
            major: frame.param_u16(0),
            minor: frame.param_u16(2),
        }
    }
}

/// A failed ioctl, typed by errno so policy above can tell the kernel whitelist
/// from the firmware (ADR-0004 §6). Typing only: what each refusal means is
/// `dpaa2-mc`'s policy.
#[derive(Debug)]
pub enum TransportRefusal {
    /// `EACCES`: the kernel fsl-mc whitelist refused the command before sending it.
    WhitelistDenied,
    /// `EBUSY`: the portal was busy.
    Busy,
    /// `ETIMEDOUT`: the MC did not answer in time.
    TimedOut,
    /// Any other transport error, carried verbatim.
    Io(io::Error),
}

impl TransportRefusal {
    /// Classify the error a failed ioctl returned.
    fn from_ioctl_error(error: io::Error) -> Self {
        match error.raw_os_error() {
            Some(libc::EACCES) => Self::WhitelistDenied,
            Some(libc::EBUSY) => Self::Busy,
            Some(libc::ETIMEDOUT) => Self::TimedOut,
            _ => Self::Io(error),
        }
    }
}

impl core::fmt::Display for TransportRefusal {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::WhitelistDenied => f.write_str(
                "the kernel fsl-mc command whitelist refused the command (EACCES); it never reached the MC",
            ),
            Self::Busy => f.write_str("the MC portal is busy (EBUSY)"),
            Self::TimedOut => f.write_str("the MC did not answer in time (ETIMEDOUT)"),
            Self::Io(error) => write!(f, "{error}"),
        }
    }
}

impl std::error::Error for TransportRefusal {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(error) => Some(error),
            _ => None,
        }
    }
}

/// A handle on one `/dev/dprc.N` MC portal.
#[derive(Debug)]
pub struct McPortal {
    device: File,
}

impl McPortal {
    /// Open the portal device node at `path` (`/dev/dprc.N`) for MC commands.
    ///
    /// # Errors
    ///
    /// Propagates the open error verbatim — `NotFound` for a missing node,
    /// `PermissionDenied` for an unprivileged caller. Both are transport
    /// refusals; what they mean is `dpaa2-mc`'s policy.
    pub fn open(path: impl AsRef<Path>) -> io::Result<Self> {
        let device = OpenOptions::new().read(true).write(true).open(path)?;
        Ok(Self { device })
    }

    #[allow(unsafe_code)]
    fn ioctl(&self, frame: &mut Frame) -> io::Result<()> {
        // SAFETY: `frame` is exactly the FRAME_LEN bytes the request code encodes
        // as the command size, and `_IOWR` has the kernel read then write only
        // those bytes for the call's duration; `device` is an open /dev/dprc.N
        // portal fd, live for the whole call. This is the one unsafe site the
        // workspace permits (ADR-0021).
        let rc = unsafe {
            libc::ioctl(
                self.device.as_raw_fd(),
                SEND_MC_COMMAND,
                frame.0.as_mut_ptr(),
            )
        };
        if rc == -1 {
            Err(io::Error::last_os_error())
        } else {
            Ok(())
        }
    }
}

impl Carrier for McPortal {
    fn carry(&mut self, mut frame: Frame) -> Result<ResponseFrame, TransportRefusal> {
        self.ioctl(&mut frame)
            .map_err(TransportRefusal::from_ioctl_error)?;
        Ok(ResponseFrame(frame.0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn send_command_request_code_matches_fsl_mc_ioctl_h() {
        // _IOWR('R', 0xE0, struct mc_command), size 64.
        assert_eq!(SEND_MC_COMMAND, 0xc040_52e0);
    }

    #[test]
    fn a_missing_node_is_the_open_io_error() {
        // A device-node error stays the io::Error of open; a missing node
        // exercises it with no board (the live face is
        // dpseci-typestate task 5.2).
        let err = McPortal::open("/dev/dprc.nonexistent-fixture").unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::NotFound);
    }

    #[test]
    fn each_transport_refusal_is_typed_by_errno() {
        let classify =
            |errno| TransportRefusal::from_ioctl_error(io::Error::from_raw_os_error(errno));
        assert!(matches!(
            classify(libc::EACCES),
            TransportRefusal::WhitelistDenied
        ));
        assert!(matches!(classify(libc::EBUSY), TransportRefusal::Busy));
        assert!(matches!(
            classify(libc::ETIMEDOUT),
            TransportRefusal::TimedOut
        ));
        assert!(matches!(
            classify(libc::ENOTTY),
            TransportRefusal::Io(e) if e.raw_os_error() == Some(libc::ENOTTY)
        ));
        // The whitelist refusal names its cause, not a firmware status.
        assert!(
            TransportRefusal::WhitelistDenied
                .to_string()
                .contains("whitelist")
        );
    }
}
