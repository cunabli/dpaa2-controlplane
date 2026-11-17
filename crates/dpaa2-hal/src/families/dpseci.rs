//! The dpseci family: its handle marker, its token-scoped verbs, and its
//! token-0 API-version query (mc-portal-backend design D1, D3, D12). Ids and
//! operand layouts mirror `restool/mc_v10/fsl_dpseci_cmd.h`; create and destroy
//! ride the dprc token, so they live in [`crate::families::dprc`].

use crate::core::frame::{CommandId, Frame, McStatus};
use crate::core::handle::{Carrier, Family, answer, sealed};
use crate::core::portal::{ApiVersion, TransportRefusal};
use crate::core::verb::{Capabilities, family_verbs};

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
const COMMAND_ID_GET_API_VERSION: CommandId = CommandId::v1(0xa09);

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

/// `struct dpseci_rsp_get_attr` (`restool/mc_v10/fsl_dpseci_cmd.h`:107), read as
/// `dpseci_get_attributes` reads it (`restool/mc_v10/dpseci.c`:314-317).
/// `options` is the raw mask; typing it into a flag vocabulary is `dpaa2-mc`'s
/// job, not the policy-free hal's.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DpseciAttributes {
    /// The dpseci object id, le32 at params byte 0.
    pub id: u32,
    /// Number of queues towards the SEC, params byte 8.
    pub num_tx_queues: u8,
    /// Number of queues back from the SEC, params byte 9.
    pub num_rx_queues: u8,
    /// The raw options mask (e.g. `DPSECI_OPT_HAS_CG`), le32 at params byte 16.
    pub options: u32,
}

/// One Tx queue: `struct dpseci_rsp_get_tx_queue`
/// (`restool/mc_v10/fsl_dpseci_cmd.h`:121), read as `dpseci_get_tx_queue` reads it
/// (`restool/mc_v10/dpseci.c`:358-359).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TxQueue {
    /// Virtual FQID for frames sent to the SEC, le32 at params byte 4.
    pub fqid: u32,
    /// SEC processing priority for the queue, params byte 8.
    pub priority: u8,
}

// The allowlisted, board-captured token-scoped dpseci verbs (descriptor IR
// allowlist rows, dpseci; ADR-0026). dpaa2-mc consumes both answers
// (`docs/findings/mc-response-surface.md` §2.4). Response layouts read from
// the pinned restool tag `lf-6.6.52-2.2.0` (mc-portal-backend design D12).
family_verbs! {
    family Dpseci;

    /// `DPSECI_CMDID_GET_ATTR`, no operands.
    GetAttributes as "get_attr" = CommandId::v1(0x004), Capabilities::NONE => DpseciAttributes {
        encode |_, _frame| {}
        decode_operands |_frame| { Some(Self) }
        decode |response| {
            DpseciAttributes {
                id: response.param_u32(0),
                num_tx_queues: response.param_u8(8),
                num_rx_queues: response.param_u8(9),
                options: response.param_u32(16),
            }
        }
    }

    /// `DPSECI_CMDID_GET_TX_QUEUE`; the operand is the queue index, relative
    /// to the object's configured count, at params 5 of `struct
    /// dpseci_cmd_get_queue`.
    GetTxQueue(pub u8) as "get_tx_queue" = CommandId::v1(0x197), Capabilities::NONE => TxQueue {
        encode |GetTxQueue(queue), frame| {
            frame.set_param_u8(5, *queue);
        }
        decode_operands |frame| { Some(GetTxQueue(frame.param_u8(5))) }
        decode |response| {
            TxQueue {
                fqid: response.param_u32(4),
                priority: response.param_u8(8),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::frame::{ResponseFrame, STATUS_OK};
    use crate::core::handle::Handle;
    use crate::core::verb::{Verb, answer_with};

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

    /// The header token of a captured command frame.
    fn token_of(captured: &[u8; 64]) -> u16 {
        u16::from_le_bytes([captured[4], captured[5]])
    }

    /// Open dpseci `id` under `token`, run `send` on the handle, close, and
    /// return every frame the handle sent.
    fn session(
        id: u32,
        token: u16,
        send: impl FnOnce(&mut Handle<Dpseci>, &mut Recorder),
    ) -> Vec<Frame> {
        let mut recorder = Recorder {
            token,
            sent: Vec::new(),
        };
        let mut handle = Handle::<Dpseci>::open(&mut recorder, id).unwrap().unwrap();
        send(&mut handle, &mut recorder);
        handle.close(&mut recorder).unwrap().unwrap();
        recorder.sent
    }

    /// The frame `verb` sends inside a dpseci session under `token`.
    fn sent<C: Verb<Family = Dpseci> + core::fmt::Debug + PartialEq>(token: u16, verb: C) -> Frame {
        let frame = session(1, token, |handle, recorder| {
            handle.send(recorder, verb).unwrap().unwrap();
        })[1];
        // The inverse, pinned against the same bytes the fixture pins the
        // encode to (bead dpaa2-controlplane-lah.21).
        assert_eq!(C::decode_operands(&frame), Some(verb));
        frame
    }

    /// A fixture's verb, sent under the token the fixture's capture names.
    type Send = fn(u16) -> Frame;

    // Each fixture names its capture by evidence id `<suite>/<stem>@L<line>`.
    #[test]
    fn open_matches_the_captured_frames() {
        let fixtures: [(&str, [u8; 64]); 1] = [(
            "V-DPDMUX-4/capture-03-step-5-status-detail@L3808",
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
            assert_eq!(session(id, 0, |_, _| {})[0].0, captured, "{at}");
        }
    }

    #[test]
    fn close_matches_the_captured_frames() {
        let fixtures: [(&str, [u8; 64]); 1] = [(
            "V-DPDMUX-4/capture-03-step-5-status-detail@L3846",
            [
                0x00, 0x00, 0x01, 0x00, 0x3a, 0x00, 0x01, 0x80, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
            ],
        )];
        for (at, captured) in fixtures {
            assert_eq!(
                session(1, token_of(&captured), |_, _| {})[1].0,
                captured,
                "{at}"
            );
        }
    }

    #[test]
    #[allow(clippy::too_many_lines)] // one row per captured fixture
    fn token_scoped_verbs_match_the_captured_frames() {
        let fixtures: &[(&str, [u8; 64], Send)] = &[
            (
                "V-DPDMUX-4/capture-03-step-5-status-detail@L3810",
                [
                    0x00, 0x00, 0x01, 0x00, 0x3a, 0x00, 0x41, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                ],
                |t| sent(t, GetAttributes),
            ),
            (
                "V-DPDMUX-4/capture-03-step-5-status-detail@L3814",
                [
                    0x00, 0x00, 0x01, 0x00, 0x3a, 0x00, 0x71, 0x19, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                ],
                |t| sent(t, GetTxQueue(0)),
            ),
            (
                "V-DPDMUX-4/capture-03-step-5-status-detail@L3828",
                [
                    0x00, 0x00, 0x01, 0x00, 0x3a, 0x00, 0x71, 0x19, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x07, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                ],
                |t| sent(t, GetTxQueue(7)),
            ),
            (
                "V-DPDMUX-4/capture-03-step-5-status-detail@L3844",
                [
                    0x00, 0x00, 0x01, 0x00, 0x3a, 0x00, 0x71, 0x19, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x0f, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                ],
                |t| sent(t, GetTxQueue(15)),
            ),
        ];
        for (at, captured, send) in fixtures {
            assert_eq!(send(token_of(captured)).0, *captured, "{at}");
        }
    }

    // Decode fixtures: the declared response bytes of each capture, cited by
    // the evidence id of its RSP line, sit in a 0xa5-poisoned answer.
    #[test]
    fn get_attributes_decodes_the_captured_fields() {
        // V-DPDMUX-4/capture-03-step-5-status-detail@L3811, the corpus's one
        // distinct dpseci answer: id, then the queue counts, then options.
        let mut declared = [0xa5; 20];
        declared[..4].copy_from_slice(&[0x00, 0x00, 0x00, 0x00]);
        declared[8..10].copy_from_slice(&[0x10, 0x10]);
        declared[16..].copy_from_slice(&[0x00, 0x00, 0x00, 0x00]);
        assert_eq!(
            GetAttributes::decode(&answer_with(0, &declared)),
            DpseciAttributes {
                id: 0,
                num_tx_queues: 16,
                num_rx_queues: 16,
                options: 0,
            }
        );
    }

    #[test]
    fn get_tx_queue_decodes_the_captured_fields() {
        // Declared bytes from params 4 (fqid) through the priority at 8.
        let fixtures = [
            (
                "V-DPDMUX-4/capture-03-step-5-status-detail@L3815",
                [0x56, 0x00, 0x00, 0x00, 0x01],
                0x56,
            ),
            (
                "V-DPDMUX-4/capture-03-step-5-status-detail@L3845",
                [0x65, 0x00, 0x00, 0x00, 0x01],
                0x65,
            ),
            (
                "V-HARVEST-1/capture-phase-5-dpseci-info@L241",
                [0xb6, 0x00, 0x00, 0x00, 0x01],
                0xb6,
            ),
        ];
        for (evidence, declared, fqid) in fixtures {
            assert_eq!(
                GetTxQueue::decode(&answer_with(4, &declared)),
                TxQueue { fqid, priority: 1 },
                "{evidence}"
            );
        }
    }

    /// Answers every frame with one fixed response.
    struct Answering(ResponseFrame);

    impl Carrier for Answering {
        fn carry(&mut self, _frame: Frame) -> Result<ResponseFrame, TransportRefusal> {
            Ok(self.0)
        }
    }

    #[test]
    fn send_decodes_the_answer_into_the_verb_readback() {
        // V-HARVEST-1/capture-phase-5-dpseci-info@L241.
        let mut carrier = Answering(answer_with(4, &[0xb6, 0x00, 0x00, 0x00, 0x01]));
        let mut handle = Handle::<Dpseci>::open(&mut carrier, 0).unwrap().unwrap();
        let queue = handle.send(&mut carrier, GetTxQueue(0)).unwrap().unwrap();
        assert_eq!(queue.fqid, 0xb6);
        handle.close(&mut carrier).unwrap().unwrap();
    }

    #[test]
    fn api_version_matches_the_captured_frames() {
        let fixtures: [(&str, [u8; 64]); 1] = [(
            "V-DPDMUX-4/capture-03-step-5-status-detail@L3812",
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

    /// evidence `V-DPDMUX-4/capture-03-step-5-status-detail@L3813`.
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
