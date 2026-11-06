//! The dpseci family: its handle marker, its token-scoped command sum, and its
//! token-0 API-version query (mc-portal-backend design D1, D3). Ids and
//! operand layouts mirror `restool/mc_v10/fsl_dpseci_cmd.h`; create and destroy
//! ride the dprc token, so they live in [`crate::DprcCommand`].

use crate::core::frame::{CommandId, Frame, McStatus};
use crate::core::handle::{Carrier, Family, FamilyCommand, answer, sealed};
use crate::core::portal::{ApiVersion, TransportRefusal};

/// The dpseci family marker.
#[derive(Debug)]
pub enum Dpseci {}

impl sealed::Sealed for Dpseci {}

impl Family for Dpseci {
    /// `DPSECI_CMDID_OPEN` (`restool/mc_v10/fsl_dpseci_cmd.h`).
    const OPEN: CommandId = CommandId::v1(0x809);
    const NAME: &'static str = "dpseci";
}

/// `DPSECI_CMDID_GET_API_VERSION` (`restool/mc_v10/fsl_dpseci_cmd.h`).
pub(crate) const COMMAND_ID_GET_API_VERSION: CommandId = CommandId::v1(0xa09);

impl Dpseci {
    /// Send `GET_API_VERSION` (token 0, no params, as `dpseci_get_api_version`
    /// in `restool/mc_v10/dpseci.c` sends it) and decode `struct
    /// dpseci_rsp_get_api_version`: le16 major at params byte 0, minor at 2.
    ///
    /// # Errors
    ///
    /// Returns the [`TransportRefusal`] when the ioctl fails; a non-OK MC
    /// status rides back as the inner `Err`.
    pub fn api_version(
        carrier: &mut impl Carrier,
    ) -> Result<Result<ApiVersion, McStatus>, TransportRefusal> {
        let response = carrier.carry(Frame::command(COMMAND_ID_GET_API_VERSION, 0))?;
        Ok(answer(response).map(|frame| ApiVersion::from_response(&frame)))
    }
}

/// The whitelisted, board-captured token-scoped dpseci commands
/// (`docs/baseline/mc-ioctl-policy.md`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DpseciCommand {
    /// `DPSECI_CMDID_GET_ATTR`, no params.
    GetAttributes,
    /// `DPSECI_CMDID_GET_TX_QUEUE`: `struct dpseci_cmd_get_queue` queue at params 5.
    GetTxQueue {
        /// The queue index, relative to the object's configured count.
        queue: u8,
    },
}

impl sealed::Sealed for DpseciCommand {}

impl FamilyCommand for DpseciCommand {
    type Family = Dpseci;

    fn encode(self) -> Frame {
        match self {
            Self::GetAttributes => Frame::command(CommandId::v1(0x004), 0),
            Self::GetTxQueue { queue } => {
                let mut frame = Frame::command(CommandId::v1(0x197), 0);
                frame.set_param_u8(5, queue);
                frame
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::frame::{ResponseFrame, STATUS_OK};
    use crate::core::handle::Handle;

    /// Records every sent frame and answers each one OK under `token`.
    struct Recorder {
        token: u16,
        sent: Vec<Frame>,
    }

    impl Carrier for Recorder {
        fn carry(&mut self, frame: Frame) -> Result<ResponseFrame, TransportRefusal> {
            self.sent.push(frame);
            Ok(ResponseFrame::new(STATUS_OK, self.token))
        }
    }

    /// Open dpseci `id` under the captured frame's token, send `command` if any,
    /// close, and return every frame the handle sent.
    fn session(id: u32, captured: &[u8; 64], command: Option<DpseciCommand>) -> Vec<Frame> {
        let mut recorder = Recorder {
            token: u16::from_le_bytes([captured[4], captured[5]]),
            sent: Vec::new(),
        };
        let mut handle = Handle::<Dpseci>::open(&mut recorder, id).unwrap().unwrap();
        if let Some(command) = command {
            handle.command(&mut recorder, command).unwrap().unwrap();
        }
        handle.close(&mut recorder).unwrap().unwrap();
        recorder.sent
    }

    // Each fixture names its capture as `models/board/<file>:<line>`.
    #[test]
    fn open_matches_the_captured_frames() {
        let fixtures: [(&str, [u8; 64]); 1] = [(
            "V-DPDMUX-4/corpus/capture-03-step-5-status-detail.mc:3808",
            [
                0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x91, 0x80, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
            ],
        )];
        for (at, captured) in fixtures {
            let id = u32::from_le_bytes([captured[8], captured[9], captured[10], captured[11]]);
            assert_eq!(session(id, &[0; 64], None)[0].0, captured, "{at}");
        }
    }

    #[test]
    fn close_matches_the_captured_frames() {
        let fixtures: [(&str, [u8; 64]); 1] = [(
            "V-DPDMUX-4/corpus/capture-03-step-5-status-detail.mc:3846",
            [
                0x00, 0x00, 0x01, 0x00, 0x3a, 0x00, 0x01, 0x80, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
            ],
        )];
        for (at, captured) in fixtures {
            assert_eq!(session(1, &captured, None)[1].0, captured, "{at}");
        }
    }

    #[test]
    #[allow(clippy::too_many_lines)] // one row per captured fixture
    fn token_scoped_commands_match_the_captured_frames() {
        let fixtures = [
            (
                "V-DPDMUX-4/corpus/capture-03-step-5-status-detail.mc:3810",
                [
                    0x00, 0x00, 0x01, 0x00, 0x3a, 0x00, 0x41, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                ],
                DpseciCommand::GetAttributes,
            ),
            (
                "V-DPDMUX-4/corpus/capture-03-step-5-status-detail.mc:3814",
                [
                    0x00, 0x00, 0x01, 0x00, 0x3a, 0x00, 0x71, 0x19, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                ],
                DpseciCommand::GetTxQueue { queue: 0 },
            ),
            (
                "V-DPDMUX-4/corpus/capture-03-step-5-status-detail.mc:3828",
                [
                    0x00, 0x00, 0x01, 0x00, 0x3a, 0x00, 0x71, 0x19, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x07, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                ],
                DpseciCommand::GetTxQueue { queue: 7 },
            ),
            (
                "V-DPDMUX-4/corpus/capture-03-step-5-status-detail.mc:3844",
                [
                    0x00, 0x00, 0x01, 0x00, 0x3a, 0x00, 0x71, 0x19, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x0f, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                ],
                DpseciCommand::GetTxQueue { queue: 15 },
            ),
        ];
        for (at, captured, command) in fixtures {
            assert_eq!(session(1, &captured, Some(command))[1].0, captured, "{at}");
        }
    }

    #[test]
    fn api_version_matches_the_captured_frames() {
        let fixtures: [(&str, [u8; 64]); 1] = [(
            "V-DPDMUX-4/corpus/capture-03-step-5-status-detail.mc:3812",
            [
                0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x91, 0xa0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
            ],
        )];
        for (at, captured) in fixtures {
            let mut recorder = Recorder {
                token: 0,
                sent: Vec::new(),
            };
            Dpseci::api_version(&mut recorder).unwrap().unwrap();
            assert_eq!(recorder.sent, [Frame(captured)], "{at}");
        }
    }

    /// `models/board/V-DPDMUX-4/corpus/capture-03-step-5-status-detail.mc` line 3813.
    const GET_API_VERSION_ANSWER: [u8; 64] = [
        0xd8, 0x00, 0x00, 0x00, 0x00, 0x00, 0x91, 0xa0, 0x05, 0x00, 0x04, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00,
    ];

    /// Answers every frame with the captured `GET_API_VERSION` response.
    struct CapturedAnswer;

    impl Carrier for CapturedAnswer {
        fn carry(&mut self, _frame: Frame) -> Result<ResponseFrame, TransportRefusal> {
            Ok(ResponseFrame(GET_API_VERSION_ANSWER))
        }
    }

    #[test]
    fn api_version_decodes_the_captured_answer() {
        assert_eq!(
            Dpseci::api_version(&mut CapturedAnswer).unwrap().unwrap(),
            ApiVersion { major: 5, minor: 4 }
        );
    }
}
