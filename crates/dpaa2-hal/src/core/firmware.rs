//! The startup firmware-version assertion (ADR-0004 §4).
//!
//! An [`Asserted`] carrier exists only after `GET_VERSION` answered with the
//! exact firmware this crate was built for, so holding one witnesses that the
//! assertion ran before any other command.

use crate::core::frame::{CommandId, Frame, McStatus, ResponseFrame};
use crate::core::handle::{Carrier, answer};
use crate::core::portal::TransportRefusal;

/// `DPMNG_CMDID_GET_VERSION` = `DPMNG_CMD(0x831)`, whitelist word 0x8311
/// (`restool/mc_v10/fsl_dpmng_cmd.h`).
const COMMAND_ID_GET_VERSION: CommandId = CommandId::v1(0x831);

// `struct dpmng_rsp_get_version` params offsets (`restool/mc_v10/fsl_dpmng_cmd.h`).
const REVISION: usize = 0;
const MAJOR: usize = 4;
const MINOR: usize = 8;

/// An MC firmware version, the `struct mc_version` triple
/// (`restool/mc_v10/fsl_dpmng.h`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FirmwareVersion {
    /// Incremented on API compatibility changes.
    pub major: u32,
    /// Incremented on backward-compatible API additions.
    pub minor: u32,
    /// Incremented on implementation changes with no API impact.
    pub revision: u32,
}

impl core::fmt::Display for FirmwareVersion {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.revision)
    }
}

/// The one firmware this crate is built for (ADR-0004 §4).
pub const BUILT_FOR_FIRMWARE: FirmwareVersion = FirmwareVersion {
    major: 10,
    minor: 39,
    revision: 0,
};

/// The firmware reported a version other than [`BUILT_FOR_FIRMWARE`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VersionMismatch {
    /// The built-for pin.
    pub expected: FirmwareVersion,
    /// The version the firmware reported.
    pub found: FirmwareVersion,
}

impl core::fmt::Display for VersionMismatch {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(
            f,
            "MC firmware {} is not the built-for firmware {}",
            self.found, self.expected
        )
    }
}

impl std::error::Error for VersionMismatch {}

/// Why the startup assertion refused; the three surfaces stay distinct
/// (mc-portal-backend design D9).
#[derive(Debug)]
pub enum AssertionRefusal {
    /// `GET_VERSION` never got an answer.
    Transport(TransportRefusal),
    /// The MC answered `GET_VERSION` with a non-OK status.
    Status(McStatus),
    /// The firmware is not the built-for one.
    Mismatch(VersionMismatch),
}

/// A carrier whose firmware matched [`BUILT_FOR_FIRMWARE`]; only
/// [`Asserted::new`] mints one.
#[derive(Debug)]
pub struct Asserted<C: Carrier> {
    carrier: C,
    version: FirmwareVersion,
}

impl<C: Carrier> Asserted<C> {
    /// Send `GET_VERSION` (token 0, no params) through `carrier` and keep it
    /// only if the firmware is exactly [`BUILT_FOR_FIRMWARE`].
    ///
    /// # Errors
    ///
    /// Returns the carrier beside the [`AssertionRefusal`]; nothing else was
    /// sent through it.
    pub fn new(mut carrier: C) -> Result<Self, (C, AssertionRefusal)> {
        let response = match carrier.carry(Frame::command(COMMAND_ID_GET_VERSION, 0)) {
            Ok(frame) => frame,
            Err(refusal) => return Err((carrier, AssertionRefusal::Transport(refusal))),
        };
        let response = match answer(response) {
            Ok(frame) => frame,
            Err(status) => return Err((carrier, AssertionRefusal::Status(status))),
        };
        let found = FirmwareVersion {
            major: response.param_u32(MAJOR),
            minor: response.param_u32(MINOR),
            revision: response.param_u32(REVISION),
        };
        if found == BUILT_FOR_FIRMWARE {
            Ok(Self {
                carrier,
                version: found,
            })
        } else {
            let mismatch = VersionMismatch {
                expected: BUILT_FOR_FIRMWARE,
                found,
            };
            Err((carrier, AssertionRefusal::Mismatch(mismatch)))
        }
    }

    /// The firmware version `GET_VERSION` answered at the assertion.
    #[must_use]
    pub fn version(&self) -> FirmwareVersion {
        self.version
    }
}

impl<C: Carrier> Carrier for Asserted<C> {
    fn carry(&mut self, frame: Frame) -> Result<ResponseFrame, TransportRefusal> {
        self.carrier.carry(frame)
    }
}

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;

    use super::*;
    use crate::core::frame::{FRAME_LEN, PARAMS, STATUS_OK, STATUS_READY};

    /// Records every sent frame and answers from a scripted queue.
    #[derive(Debug, Default)]
    struct Mock {
        sent: Vec<Frame>,
        answers: VecDeque<Result<ResponseFrame, TransportRefusal>>,
    }

    impl Mock {
        fn answering(
            answers: impl IntoIterator<Item = Result<ResponseFrame, TransportRefusal>>,
        ) -> Self {
            Self {
                sent: Vec::new(),
                answers: answers.into_iter().collect(),
            }
        }
    }

    impl Carrier for Mock {
        fn carry(&mut self, frame: Frame) -> Result<ResponseFrame, TransportRefusal> {
            self.sent.push(frame);
            self.answers.pop_front().expect("a scripted answer")
        }
    }

    /// Lets a test lend the mock to [`Asserted`] and inspect it afterwards.
    impl Carrier for &mut Mock {
        fn carry(&mut self, frame: Frame) -> Result<ResponseFrame, TransportRefusal> {
            (**self).carry(frame)
        }
    }

    /// An OK `GET_VERSION` answer laid out as `struct dpmng_rsp_get_version`:
    /// packed le32 `revision`, `version_major`, `version_minor` from params byte 0.
    fn version_response(major: u32, minor: u32, revision: u32) -> ResponseFrame {
        let mut response = ResponseFrame::new(STATUS_OK, 0);
        response.set_param_u32(REVISION, revision);
        response.set_param_u32(MAJOR, major);
        response.set_param_u32(MINOR, minor);
        response
    }

    #[test]
    fn the_pin_is_10_39_0() {
        assert_eq!(BUILT_FOR_FIRMWARE.to_string(), "10.39.0");
    }

    #[test]
    fn get_version_is_the_whitelisted_word_with_token_zero_and_no_params() {
        let mut mock = Mock::answering([Ok(version_response(10, 39, 0))]);
        Asserted::new(&mut mock).unwrap();
        let sent = mock.sent[0];
        assert_eq!(sent.command_id().raw(), 0x8311);
        assert_eq!(sent.status(), STATUS_READY);
        assert_eq!(sent.token(), 0);
        assert!((0..FRAME_LEN - PARAMS).all(|at| sent.param_u8(at) == 0));
    }

    /// evidence `V-FLIP-DPIO-1/capture-phase-vum-api-version@L2`.
    const GET_VERSION: [u8; 64] = [
        0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x11, 0x83, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00,
    ];

    /// evidence `V-FLIP-DPIO-1/capture-phase-vum-api-version@L3`.
    const GET_VERSION_10_39_0: [u8; 64] = [
        0xc1, 0x00, 0x00, 0x00, 0x00, 0x00, 0x11, 0x83, 0x00, 0x00, 0x00, 0x00, 0x0a, 0x00, 0x00,
        0x00, 0x27, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00,
    ];

    #[test]
    fn the_assertion_matches_the_captured_get_version_exchange() {
        let mut mock = Mock::answering([Ok(ResponseFrame(GET_VERSION_10_39_0))]);
        let version = Asserted::new(&mut mock).unwrap().version();
        assert_eq!(version, BUILT_FOR_FIRMWARE);
        assert_eq!(mock.sent[0].0, GET_VERSION);
    }

    #[test]
    fn a_matching_firmware_yields_a_carrier_that_delegates() {
        let ok = ResponseFrame::new(STATUS_OK, 0);
        let mut mock = Mock::answering([Ok(version_response(10, 39, 0)), Ok(ok)]);
        let mut asserted = Asserted::new(&mut mock).unwrap();
        let probe = Frame::command(CommandId::v1(0x805), 0x42);
        assert_eq!(asserted.carry(probe).unwrap(), ok);
        assert_eq!(mock.sent, [mock.sent[0], probe]);
    }

    #[test]
    fn decode_reads_the_dpmng_rsp_get_version_offsets() {
        for (major, minor, revision) in [(11, 39, 0), (10, 40, 0), (10, 39, 1)] {
            let mut mock = Mock::answering([Ok(version_response(major, minor, revision))]);
            let Err((_, AssertionRefusal::Mismatch(mismatch))) = Asserted::new(&mut mock) else {
                panic!("expected a version mismatch");
            };
            assert_eq!(
                mismatch.found,
                FirmwareVersion {
                    major,
                    minor,
                    revision
                }
            );
        }
    }

    #[test]
    fn a_mismatch_names_both_versions_returns_the_carrier_and_sends_nothing_more() {
        let mock = Mock::answering([Ok(version_response(10, 37, 0))]);
        let Err((mock, AssertionRefusal::Mismatch(mismatch))) = Asserted::new(mock) else {
            panic!("expected a version mismatch");
        };
        assert_eq!(mismatch.expected, BUILT_FOR_FIRMWARE);
        assert_eq!(
            mismatch.to_string(),
            "MC firmware 10.37.0 is not the built-for firmware 10.39.0"
        );
        assert_eq!(mock.sent.len(), 1);
        assert!(mock.answers.is_empty());
    }

    #[test]
    fn a_non_ok_status_surfaces_as_its_own_refusal() {
        let mut mock = Mock::answering([Ok(ResponseFrame::new(0x4, 0))]);
        assert!(matches!(
            Asserted::new(&mut mock),
            Err((_, AssertionRefusal::Status(McStatus::NoPrivilege)))
        ));
    }

    #[test]
    fn a_transport_refusal_surfaces_as_its_own_refusal() {
        let mut mock = Mock::answering([Err(TransportRefusal::WhitelistDenied)]);
        assert!(matches!(
            Asserted::new(&mut mock),
            Err((
                _,
                AssertionRefusal::Transport(TransportRefusal::WhitelistDenied)
            ))
        ));
    }
}
