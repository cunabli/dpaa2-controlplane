//! The MC-portal ioctl transport: the `/dev/dprc.N` MC-command primitive
//! (ADR-0021).
//!
//! This is the workspace's single unsafe module (ADR-0018). It encodes a
//! 64-byte MC command, sends it through the fsl-mc-uapi `RESTOOL_SEND_MC_COMMAND`
//! ioctl, and decodes the typed response — nothing more. The command vocabulary
//! is a closed sum ([`DpseciRead`]) over exactly the whitelisted dpseci reads
//! (`docs/baseline/mc-ioctl-policy.md`): a write command id is unrepresentable
//! by construction, never forbidden by review.
//!
//! Policy stays out (ADR-0018): the primitive types three outcomes and judges
//! none of them. A completed read is [`Outcome::Response`]; an MC refusal is the
//! header status [`Outcome::Status`]; a transport refusal on the ioctl is the
//! typed [`TransportRefusal`] (ADR-0004 §6), and a device-node error at open is
//! the `io::Error` of [`McPortal::open`]. Retry, tolerance, and error mapping
//! belong to `dpaa2-mc`.

use std::fs::{File, OpenOptions};
use std::io;
use std::os::fd::AsRawFd;
use std::path::Path;

use crate::core::frame::{CommandId, FRAME_LEN, Frame, ResponseFrame, STATUS_OK};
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

// dpseci command ids = `DPSECI_CMD_V1(id)` = `(id << 4) | 1` (fsl_dpseci_cmd.h),
// each matched against its `fsl_mc_accepted_cmds[]` row in
// `docs/baseline/mc-ioctl-policy.md`.
/// `DPSECI_CMDID_OPEN` — whitelist row 42 (OPEN).
const COMMAND_ID_OPEN: CommandId = CommandId::v1(0x809);
/// `DPSECI_CMDID_GET_ATTR` — whitelist row 38 (`GET_ATTR`).
const COMMAND_ID_GET_ATTR: CommandId = CommandId::v1(0x004);
/// `DPSECI_CMDID_GET_API_VERSION` — whitelist row 43 (`GET_API_VERSION`).
const COMMAND_ID_GET_API_VERSION: CommandId = CommandId::v1(0xa09);
/// `DPSECI_CMDID_GET_TX_QUEUE` — whitelist row 24 (`DPSECI_GET_TX_QUEUE`).
const COMMAND_ID_GET_TX_QUEUE: CommandId = CommandId::v1(0x197);
/// `DPSECI_CMDID_CLOSE` — whitelist row 41 (CLOSE).
const COMMAND_ID_CLOSE: CommandId = CommandId::v1(0x800);

/// The closed command vocabulary: exactly the whitelisted dpseci reads this
/// primitive encodes (`docs/baseline/mc-ioctl-policy.md`, dpseci info row). No
/// variant carries a create/destroy/set id, so a write is unrepresentable —
/// ADR-0021's fence is the type, not a review rule.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DpseciRead {
    /// Open a control session on a dpseci object by id; the response carries the
    /// [`Token`] every later command needs.
    Open {
        /// The dpseci object id to open.
        dpseci_id: u32,
    },
    /// Read the object attributes (id, queue counts, options mask).
    GetAttributes {
        /// The session token from [`DpseciRead::Open`].
        token: Token,
    },
    /// Read the dpseci API version (no token — a module-global query).
    GetApiVersion,
    /// Read one Tx queue's attributes (fqid, priority).
    GetTxQueue {
        /// The session token from [`DpseciRead::Open`].
        token: Token,
        /// The queue index, relative to the object's configured count.
        queue: u8,
    },
    /// Close the control session.
    Close {
        /// The session token from [`DpseciRead::Open`].
        token: Token,
    },
}

/// dpseci attributes decoded from a `GET_ATTR` response (`struct
/// dpseci_rsp_get_attr`, `fsl_dpseci_cmd.h`). `options` is the raw mask; typing it
/// into a flag vocabulary is `dpaa2-mc`'s job, not the policy-free HAL's.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DpseciAttributes {
    /// The dpseci object id.
    pub id: u32,
    /// Number of queues towards the SEC.
    pub num_tx_queues: u8,
    /// Number of queues back from the SEC.
    pub num_rx_queues: u8,
    /// The raw options mask (e.g. `DPSECI_OPT_HAS_CG`).
    pub options: u32,
}

/// A family's API version from its `GET_API_VERSION` response.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ApiVersion {
    /// Major version.
    pub major: u16,
    /// Minor version.
    pub minor: u16,
}

/// One Tx queue's attributes from a `GET_TX_QUEUE` response.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TxQueue {
    /// Virtual FQID for frames sent to the SEC.
    pub fqid: u32,
    /// SEC processing priority for the queue.
    pub priority: u8,
}

/// A decoded response, one variant per [`DpseciRead`] command.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReadResponse {
    /// An [`DpseciRead::Open`] session token.
    Opened(Token),
    /// [`DpseciRead::GetAttributes`] attributes.
    Attributes(DpseciAttributes),
    /// [`DpseciRead::GetApiVersion`] version.
    ApiVersion(ApiVersion),
    /// [`DpseciRead::GetTxQueue`] queue attributes.
    TxQueue(TxQueue),
    /// [`DpseciRead::Close`] completed (no payload).
    Closed,
}

/// The two outcomes the ioctl can return once it succeeds as a transport. The
/// third outcome — a [`TransportRefusal`] — is the `Err` [`McPortal::execute`]
/// returns, never a value here.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// The MC answered `OK`: a decoded response.
    Response(ReadResponse),
    /// The MC answered with a non-OK status (a refusal it judged itself).
    Status(McStatus),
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

impl DpseciRead {
    /// Encode this command into its 64-byte `struct mc_command` frame, mirroring
    /// the flib encoders in `restool/mc_v10/dpseci.c` (command flags zero, as
    /// restool sends for these reads).
    fn encode(self) -> Frame {
        let (command_id, token) = match self {
            Self::Open { .. } => (COMMAND_ID_OPEN, 0),
            Self::GetAttributes { token } => (COMMAND_ID_GET_ATTR, token.0),
            Self::GetApiVersion => (COMMAND_ID_GET_API_VERSION, 0),
            Self::GetTxQueue { token, .. } => (COMMAND_ID_GET_TX_QUEUE, token.0),
            Self::Close { token } => (COMMAND_ID_CLOSE, token.0),
        };
        let mut frame = Frame::command(command_id, token);
        match self {
            // struct dpseci_cmd_open: dpseci_id at params byte 0.
            Self::Open { dpseci_id } => frame.set_param_u32(0, dpseci_id),
            // struct dpseci_cmd_get_queue: pad[5] then queue at params byte 5.
            Self::GetTxQueue { queue, .. } => frame.set_param_u8(5, queue),
            Self::GetAttributes { .. } | Self::GetApiVersion | Self::Close { .. } => {}
        }
        frame
    }

    /// Decode the response frame for this command (response layouts in
    /// `restool/mc_v10/fsl_dpseci_cmd.h`). The caller invokes this only after the
    /// header status read as OK.
    fn decode_response(self, frame: &Frame) -> ReadResponse {
        match self {
            Self::Open { .. } => ReadResponse::Opened(Token(frame.token())),
            // struct dpseci_rsp_get_attr: id@0, num_tx@8, num_rx@9, options@16.
            Self::GetAttributes { .. } => ReadResponse::Attributes(DpseciAttributes {
                id: frame.param_u32(0),
                num_tx_queues: frame.param_u8(8),
                num_rx_queues: frame.param_u8(9),
                options: frame.param_u32(16),
            }),
            // struct dpseci_rsp_get_api_version: major@0, minor@2.
            Self::GetApiVersion => ReadResponse::ApiVersion(ApiVersion {
                major: frame.param_u16(0),
                minor: frame.param_u16(2),
            }),
            // struct dpseci_rsp_get_tx_queue: pad@0, fqid@4, priority@8.
            Self::GetTxQueue { .. } => ReadResponse::TxQueue(TxQueue {
                fqid: frame.param_u32(4),
                priority: frame.param_u8(8),
            }),
            Self::Close { .. } => ReadResponse::Closed,
        }
    }
}

/// Split a completed-ioctl frame into its [`Outcome`]: the header status decides
/// between a decoded response and an MC refusal. Pure, so every outcome is
/// fixture-testable without a device.
fn interpret(command: DpseciRead, frame: &Frame) -> Outcome {
    let status = frame.status();
    if status == STATUS_OK {
        Outcome::Response(command.decode_response(frame))
    } else {
        Outcome::Status(McStatus::from_code(status))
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

    /// Send one read command and return its [`Outcome`].
    ///
    /// # Errors
    ///
    /// Returns the [`TransportRefusal`] when the ioctl fails — the kernel
    /// whitelist `-EACCES`, busy, timeout, or any other transport error. An
    /// MC-judged refusal is not an error here: it rides back as
    /// [`Outcome::Status`].
    pub fn execute(&self, command: DpseciRead) -> Result<Outcome, TransportRefusal> {
        let mut frame = command.encode();
        self.ioctl(&mut frame)
            .map_err(TransportRefusal::from_ioctl_error)?;
        Ok(interpret(command, &frame))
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
    use crate::core::frame::{HEADER_STATUS, HEADER_TOKEN, PARAMS, STATUS_READY};

    #[test]
    fn command_ids_are_the_v1_macro_and_match_the_whitelist() {
        // DPSECI_CMD_V1(id) = (id << 4) | 1, and each id is its whitelist row.
        let v1 = |id: u16| (id << 4) | 1;
        assert_eq!(COMMAND_ID_OPEN.raw(), v1(0x809));
        assert_eq!(COMMAND_ID_GET_ATTR.raw(), v1(0x004));
        assert_eq!(COMMAND_ID_GET_API_VERSION.raw(), v1(0xa09));
        assert_eq!(COMMAND_ID_GET_TX_QUEUE.raw(), v1(0x197));
        assert_eq!(COMMAND_ID_CLOSE.raw(), v1(0x800));
        // The literal words the consts carried before CommandId (fsl_dpseci_cmd.h).
        assert_eq!(COMMAND_ID_OPEN.raw(), 0x8091);
        assert_eq!(COMMAND_ID_GET_ATTR.raw(), 0x0041);
        assert_eq!(COMMAND_ID_GET_API_VERSION.raw(), 0xa091);
        assert_eq!(COMMAND_ID_GET_TX_QUEUE.raw(), 0x1971);
        assert_eq!(COMMAND_ID_CLOSE.raw(), 0x8001);
        // Whitelist match rule `cmdid & mask == value` (mc-ioctl-policy.md).
        assert_eq!(COMMAND_ID_OPEN.raw() & 0xfc00, 0x8000); // row 42 OPEN
        assert_eq!(COMMAND_ID_GET_ATTR.raw() & 0xfff0, 0x0040); // row 38 GET_ATTR
        assert_eq!(COMMAND_ID_GET_API_VERSION.raw() & 0xfc00, 0xa000); // row 43 GET_API_VERSION
        assert_eq!(COMMAND_ID_GET_TX_QUEUE.raw() & 0xfff0, 0x1970); // row 24 DPSECI_GET_TX_QUEUE
        assert_eq!(COMMAND_ID_CLOSE.raw() & 0xfff0, 0x8000); // row 41 CLOSE
    }

    #[test]
    fn send_command_request_code_matches_fsl_mc_ioctl_h() {
        // _IOWR('R', 0xE0, struct mc_command), size 64.
        assert_eq!(SEND_MC_COMMAND, 0xc040_52e0);
    }

    fn header(frame: &Frame) -> (u8, u16, CommandId) {
        (frame.status(), frame.token(), frame.command_id())
    }

    #[test]
    fn open_encodes_the_golden_frame() {
        let frame = DpseciRead::Open {
            dpseci_id: 0x0102_0304,
        }
        .encode();
        assert_eq!(header(&frame), (STATUS_READY, 0, COMMAND_ID_OPEN));
        assert_eq!(&frame.0[PARAMS..PARAMS + 4], &[0x04, 0x03, 0x02, 0x01]);
        assert!(frame.0[PARAMS + 4..].iter().all(|&b| b == 0));
    }

    #[test]
    fn get_attributes_encodes_the_golden_frame() {
        let frame = DpseciRead::GetAttributes {
            token: Token(0xABCD),
        }
        .encode();
        assert_eq!(header(&frame), (STATUS_READY, 0xABCD, COMMAND_ID_GET_ATTR));
        assert!(frame.0[PARAMS..].iter().all(|&b| b == 0));
    }

    #[test]
    fn get_api_version_encodes_the_golden_frame() {
        let frame = DpseciRead::GetApiVersion.encode();
        assert_eq!(
            header(&frame),
            (STATUS_READY, 0, COMMAND_ID_GET_API_VERSION)
        );
        assert!(frame.0[PARAMS..].iter().all(|&b| b == 0));
    }

    #[test]
    fn get_tx_queue_encodes_the_golden_frame() {
        let frame = DpseciRead::GetTxQueue {
            token: Token(0x11),
            queue: 7,
        }
        .encode();
        assert_eq!(
            header(&frame),
            (STATUS_READY, 0x11, COMMAND_ID_GET_TX_QUEUE)
        );
        // Queue sits at params byte 5 (pad[5] then queue).
        assert_eq!(frame.0[PARAMS + 5], 7);
        assert_eq!(frame.0[PARAMS], 0);
    }

    #[test]
    fn close_encodes_the_golden_frame() {
        let frame = DpseciRead::Close { token: Token(0x22) }.encode();
        assert_eq!(header(&frame), (STATUS_READY, 0x22, COMMAND_ID_CLOSE));
        assert!(frame.0[PARAMS..].iter().all(|&b| b == 0));
    }

    // Build a response frame: status byte plus a params payload from byte PARAMS.
    fn response(status: u8, params: &[(usize, &[u8])]) -> Frame {
        let mut frame = [0u8; FRAME_LEN];
        frame[HEADER_STATUS] = status;
        for (at, bytes) in params {
            frame[PARAMS + at..PARAMS + at + bytes.len()].copy_from_slice(bytes);
        }
        Frame(frame)
    }

    #[test]
    fn outcome_one_decodes_an_ok_attributes_response() {
        // id=5, num_tx=16, num_rx=16, options=DPSECI_OPT_HAS_CG (0x20).
        let frame = response(
            STATUS_OK,
            &[
                (0, &5u32.to_le_bytes()),
                (8, &[16]),
                (9, &[16]),
                (16, &0x20u32.to_le_bytes()),
            ],
        );
        let outcome = interpret(DpseciRead::GetAttributes { token: Token(1) }, &frame);
        assert_eq!(
            outcome,
            Outcome::Response(ReadResponse::Attributes(DpseciAttributes {
                id: 5,
                num_tx_queues: 16,
                num_rx_queues: 16,
                options: 0x20,
            }))
        );
    }

    #[test]
    fn outcome_one_decodes_api_version_and_tx_queue_and_token() {
        let ver = response(
            STATUS_OK,
            &[(0, &5u16.to_le_bytes()), (2, &4u16.to_le_bytes())],
        );
        assert_eq!(
            interpret(DpseciRead::GetApiVersion, &ver),
            Outcome::Response(ReadResponse::ApiVersion(ApiVersion { major: 5, minor: 4 }))
        );

        let q = response(STATUS_OK, &[(4, &0xdead_beefu32.to_le_bytes()), (8, &[2])]);
        assert_eq!(
            interpret(
                DpseciRead::GetTxQueue {
                    token: Token(1),
                    queue: 0
                },
                &q
            ),
            Outcome::Response(ReadResponse::TxQueue(TxQueue {
                fqid: 0xdead_beef,
                priority: 2
            }))
        );

        // Open reads its token from the response header, not params.
        let mut opened = [0u8; FRAME_LEN];
        opened[HEADER_TOKEN..HEADER_TOKEN + 2].copy_from_slice(&0x0777u16.to_le_bytes());
        assert_eq!(
            interpret(DpseciRead::Open { dpseci_id: 1 }, &Frame(opened)),
            Outcome::Response(ReadResponse::Opened(Token(0x0777)))
        );
        assert_eq!(Token(0x0777).value(), 0x0777);
    }

    #[test]
    fn outcome_two_surfaces_a_non_ok_status() {
        // 0x4 No privilege (mc-status.md) — an MC refusal, not a transport error.
        let frame = response(0x4, &[]);
        assert_eq!(
            interpret(DpseciRead::GetAttributes { token: Token(1) }, &frame),
            Outcome::Status(McStatus::NoPrivilege)
        );
        // An unlisted code rides back verbatim.
        assert_eq!(
            interpret(DpseciRead::GetApiVersion, &response(0x2, &[])),
            Outcome::Status(McStatus::Unknown(0x2))
        );
    }

    #[test]
    fn outcome_three_is_the_transport_error_on_a_missing_node() {
        // A device-node error stays the io::Error of open; a missing node
        // exercises it with no board (the live face is
        // dpseci-typestate task 5.2).
        let err = McPortal::open("/dev/dprc.nonexistent-fixture").unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::NotFound);
    }

    #[test]
    fn outcome_three_types_each_transport_refusal_by_errno() {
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

    // Any read across all five variants, for the property blocks below.
    fn any_read() -> impl proptest::strategy::Strategy<Value = DpseciRead> {
        use proptest::prelude::*;
        prop_oneof![
            any::<u32>().prop_map(|dpseci_id| DpseciRead::Open { dpseci_id }),
            any::<u16>().prop_map(|token| DpseciRead::GetAttributes {
                token: Token(token)
            }),
            Just(DpseciRead::GetApiVersion),
            (any::<u16>(), any::<u8>()).prop_map(|(token, queue)| DpseciRead::GetTxQueue {
                token: Token(token),
                queue,
            }),
            any::<u16>().prop_map(|token| DpseciRead::Close {
                token: Token(token)
            }),
        ]
    }

    // Property round-trips over every read and status byte: the lean
    // substitute for miri and fuzzing (ADR-0004 §6).
    proptest::proptest! {
        #[test]
        fn encode_reads_back_command_id_token_and_operands(command in any_read()) {
            let frame = command.encode();
            let params_zero = frame.0[PARAMS..].iter().all(|&b| b == 0);
            match command {
                DpseciRead::Open { dpseci_id } => {
                    proptest::prop_assert_eq!(header(&frame), (STATUS_READY, 0, COMMAND_ID_OPEN));
                    proptest::prop_assert_eq!(frame.param_u32(0), dpseci_id);
                }
                DpseciRead::GetAttributes { token } => {
                    proptest::prop_assert_eq!(
                        header(&frame),
                        (STATUS_READY, token.0, COMMAND_ID_GET_ATTR)
                    );
                    proptest::prop_assert!(params_zero);
                }
                DpseciRead::GetApiVersion => {
                    proptest::prop_assert_eq!(
                        header(&frame),
                        (STATUS_READY, 0, COMMAND_ID_GET_API_VERSION)
                    );
                    proptest::prop_assert!(params_zero);
                }
                DpseciRead::GetTxQueue { token, queue } => {
                    proptest::prop_assert_eq!(
                        header(&frame),
                        (STATUS_READY, token.0, COMMAND_ID_GET_TX_QUEUE)
                    );
                    proptest::prop_assert_eq!(frame.param_u8(5), queue);
                }
                DpseciRead::Close { token } => {
                    proptest::prop_assert_eq!(header(&frame), (STATUS_READY, token.0, COMMAND_ID_CLOSE));
                    proptest::prop_assert!(params_zero);
                }
            }
        }

        #[test]
        fn interpret_splits_on_the_status_byte(command in any_read(), status: u8) {
            let outcome = interpret(command, &response(status, &[]));
            if status == STATUS_OK {
                proptest::prop_assert!(matches!(outcome, Outcome::Response(_)));
            } else {
                proptest::prop_assert_eq!(outcome, Outcome::Status(McStatus::from_code(status)));
            }
        }
    }
}
