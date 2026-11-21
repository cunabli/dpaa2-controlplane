//! The dpdmux family: its handle marker, its token-scoped verbs, and its
//! token-0 API-version query (mc-portal-backend design D1, D3, D12). Ids and
//! operand layouts mirror `restool/mc_v10/fsl_dpdmux_cmd.h`; create and destroy
//! ride the dprc token, so they live in [`crate::families::dprc`].

use crate::core::frame::{CommandId, Frame, McStatus};
use crate::core::handle::{Carrier, Family, answer, sealed};
use crate::core::portal::{ApiVersion, TransportRefusal};
use crate::core::verb::{Capabilities, family_verbs};

/// The dpdmux family marker.
#[derive(Debug)]
pub enum Dpdmux {}

impl sealed::Sealed for Dpdmux {}

impl Family for Dpdmux {
    /// `DPDMUX_CMDID_OPEN` (`restool/mc_v10/fsl_dpdmux_cmd.h`).
    const OPEN: CommandId = CommandId::v1(0x806);
    const NAME: &'static str = "dpdmux";
}

/// `DPDMUX_CMDID_GET_API_VERSION` (`restool/mc_v10/fsl_dpdmux_cmd.h`).
const COMMAND_ID_GET_API_VERSION: CommandId = CommandId::v1(0xa06);

impl Dpdmux {
    /// Send `GET_API_VERSION` (token 0, no params, as `dpdmux_get_api_version`
    /// in `restool/mc_v10/dpdmux.c` sends it) and decode `struct
    /// dpdmux_rsp_get_api_version`: le16 major at params byte 0, minor at 2.
    ///
    /// # Errors
    ///
    /// Returns the [`TransportRefusal`] when the ioctl fails; a non-OK MC
    /// status rides back as the inner `Err`.
    pub fn api_version(
        carrier: &mut impl Carrier,
    ) -> Result<Result<ApiVersion, McStatus>, TransportRefusal> {
        let response = carrier.carry(Frame::command(COMMAND_ID_GET_API_VERSION, 0))?;
        Ok(answer(response).map(|frame| ApiVersion {
            major: frame.param_u16(0),
            minor: frame.param_u16(2),
        }))
    }
}

/// `struct dpdmux_rsp_get_attr` (`restool/mc_v10/fsl_dpdmux_cmd.h`:128, the V2
/// layout at the pinned tag), read as `dpdmux_get_attributes` reads it
/// (`restool/mc_v10/dpdmux.c`:316-322).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DpdmuxAttributes {
    /// `enum dpdmux_method` (`restool/mc_v10/fsl_dpdmux.h`), raw so an
    /// out-of-enum value is kept, not refused; params byte 0.
    pub method: u8,
    /// `enum dpdmux_manip` (`restool/mc_v10/fsl_dpdmux.h`), raw; params byte 1.
    pub manip: u8,
    /// Number of interfaces, uplink excluded, le16 at params byte 2.
    pub num_ifs: u16,
    /// The memory size, le16 at params byte 4.
    pub mem_size: u16,
    /// The default interface, le16 at params byte 6.
    pub default_if: u16,
    /// The dpdmux object id, le32 at params byte 16.
    pub id: u32,
    /// The raw `DPDMUX_OPT_*` mask (`restool/mc_v10/fsl_dpdmux.h`), le64 at params byte 24.
    pub options: u64,
}

// The allowlisted, board-captured token-scoped dpdmux verbs (descriptor IR
// allowlist rows, dpdmux; ADR-0026). dpaa2-mc consumes all three answers
// (`docs/findings/mc-response-surface.md` §2.4). Response layouts read from
// the pinned restool tag `lf-6.6.52-2.2.0` (mc-portal-backend design D12).
family_verbs! {
    family Dpdmux;

    /// `DPDMUX_CMDID_GET_ATTR` (`DPDMUX_CMD_V2`), no operands. The V3 and V4
    /// forms wait for a capture.
    GetAttributes as "get_attr" = CommandId::versioned(0x004, 2), Capabilities::NONE => DpdmuxAttributes {
        encode |_, _frame| {}
        decode_operands |_frame| { Some(Self) }
        decode |response| {
            DpdmuxAttributes {
                method: response.param_u8(0),
                manip: response.param_u8(1),
                num_ifs: response.param_u16(2),
                mem_size: response.param_u16(4),
                default_if: response.param_u16(6),
                id: response.param_u32(16),
                options: response.param_u64(24),
            }
        }
    }

    /// `DPDMUX_CMDID_IF_GET_COUNTER`; operands: the interface index and the
    /// counter, `struct dpdmux_cmd_if_get_counter` `if_id` at params 0,
    /// `counter_type` at 2. The value is the le64 at params byte 8 of `struct
    /// dpdmux_rsp_if_get_counter` (`restool/mc_v10/fsl_dpdmux_cmd.h`:82;
    /// `restool/mc_v10/dpdmux.c`:398).
    IfGetCounter(pub u16, pub DpdmuxCounter) as "if_get_counter" = CommandId::v1(0x0b2), Capabilities::NONE => u64 {
        encode |IfGetCounter(interface, counter), frame| {
            frame.set_param_u16(0, *interface);
            frame.set_param_u8(2, *counter as u8);
        }
        decode_operands |frame| {
            Some(IfGetCounter(frame.param_u16(0), DpdmuxCounter::from_code(frame.param_u8(2))?))
        }
        decode |response| { response.param_u64(8) }
    }

    /// `DPDMUX_CMDID_GET_MAX_FRAME_LENGTH`; the operand is the interface
    /// index, `struct dpdmux_cmd_get_max_frame_len` `if_id` at params 0. The
    /// length is the le16 at params byte 0 of `struct
    /// dpdmux_rsp_get_max_frame_len` (`restool/mc_v10/fsl_dpdmux_cmd.h`:152;
    /// `restool/mc_v10/dpdmux.c`:440), written over the command's `if_id`.
    GetMaxFrameLength(pub u16) as "get_max_frame_length" = CommandId::v1(0x0a2), Capabilities::NONE => u16 {
        encode |GetMaxFrameLength(interface), frame| {
            frame.set_param_u16(0, *interface);
        }
        decode_operands |frame| { Some(GetMaxFrameLength(frame.param_u16(0))) }
        decode |response| { response.param_u16(0) }
    }
}

/// A dpdmux interface counter, mirroring `enum dpdmux_counter_type`
/// (`restool/mc_v10/fsl_dpdmux.h`, which documents each counter).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum DpdmuxCounter {
    /// `DPDMUX_CNT_ING_FRAME`.
    IngFrame = 0x0,
    /// `DPDMUX_CNT_ING_BYTE`.
    IngByte = 0x1,
    /// `DPDMUX_CNT_ING_FLTR_FRAME`.
    IngFltrFrame = 0x2,
    /// `DPDMUX_CNT_ING_FRAME_DISCARD`.
    IngFrameDiscard = 0x3,
    /// `DPDMUX_CNT_ING_MCAST_FRAME`.
    IngMcastFrame = 0x4,
    /// `DPDMUX_CNT_ING_MCAST_BYTE`.
    IngMcastByte = 0x5,
    /// `DPDMUX_CNT_ING_BCAST_FRAME`.
    IngBcastFrame = 0x6,
    /// `DPDMUX_CNT_ING_BCAST_BYTES`.
    IngBcastBytes = 0x7,
    /// `DPDMUX_CNT_EGR_FRAME`.
    EgrFrame = 0x8,
    /// `DPDMUX_CNT_EGR_BYTE`.
    EgrByte = 0x9,
    /// `DPDMUX_CNT_EGR_FRAME_DISCARD`.
    EgrFrameDiscard = 0xa,
    /// `DPDMUX_CNT_ING_NO_BUFFER_DISCARD`.
    IngNoBufferDiscard = 0xb,
}

impl DpdmuxCounter {
    /// Every counter in id order, as restool reads them and the operand decode maps them.
    pub const ALL: [Self; 12] = [
        Self::IngFrame,
        Self::IngByte,
        Self::IngFltrFrame,
        Self::IngFrameDiscard,
        Self::IngMcastFrame,
        Self::IngMcastByte,
        Self::IngBcastFrame,
        Self::IngBcastBytes,
        Self::EgrFrame,
        Self::EgrByte,
        Self::EgrFrameDiscard,
        Self::IngNoBufferDiscard,
    ];

    /// The counter whose id is `code`, or `None` outside the enum (bead
    /// dpaa2-controlplane-lah.21).
    fn from_code(code: u8) -> Option<Self> {
        Self::ALL.into_iter().find(|counter| *counter as u8 == code)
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

    /// Open dpdmux `id` under `token`, run `send` on the handle, close, and
    /// return every frame the handle sent.
    fn session(
        id: u32,
        token: u16,
        send: impl FnOnce(&mut Handle<Dpdmux>, &mut Recorder),
    ) -> Vec<Frame> {
        let mut recorder = Recorder {
            token,
            sent: Vec::new(),
        };
        let mut handle = Handle::<Dpdmux>::open(&mut recorder, id).unwrap().unwrap();
        send(&mut handle, &mut recorder);
        handle.close(&mut recorder).unwrap().unwrap();
        recorder.sent
    }

    /// The frame `verb` sends inside a dpdmux session under `token`.
    fn sent<C: Verb<Family = Dpdmux> + core::fmt::Debug + PartialEq>(token: u16, verb: C) -> Frame {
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
        let fixtures: [(&str, [u8; 64]); 2] = [
            (
                "V-DPDMUX-4/capture-03-step-5-status-detail@L2786",
                [
                    0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x61, 0x80, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                ],
            ),
            (
                "V-DPDMUX-4/capture-04-step-6-idempotent-ensure@L12710",
                [
                    0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x61, 0x80, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                ],
            ),
        ];
        for (at, captured) in fixtures {
            let id = u32::from_le_bytes([captured[8], captured[9], captured[10], captured[11]]);
            assert_eq!(session(id, 0, |_, _| {})[0].0, captured, "{at}");
        }
    }

    #[test]
    fn close_matches_the_captured_frames() {
        let fixtures: [(&str, [u8; 64]); 3] = [
            (
                "V-DPDMUX-4/capture-03-step-5-status-detail@L2876",
                [
                    0x00, 0x00, 0x01, 0x00, 0x94, 0x03, 0x01, 0x80, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                ],
            ),
            (
                "V-DPDMUX-4/capture-04-step-6-idempotent-ensure@L12800",
                [
                    0x00, 0x00, 0x01, 0x00, 0x27, 0x02, 0x01, 0x80, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                ],
            ),
            (
                "V-DPDMUX-4/capture-05-step-6b-converged-dry-run@L10144",
                [
                    0x00, 0x00, 0x01, 0x00, 0x7e, 0x01, 0x01, 0x80, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                ],
            ),
        ];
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
                "V-DPDMUX-4/capture-03-step-5-status-detail@L2788",
                [
                    0x00, 0x00, 0x01, 0x00, 0x94, 0x03, 0x42, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                ],
                |t| sent(t, GetAttributes),
            ),
            (
                "V-DPDMUX-4/capture-04-step-6-idempotent-ensure@L12712",
                [
                    0x00, 0x00, 0x01, 0x00, 0x27, 0x02, 0x42, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                ],
                |t| sent(t, GetAttributes),
            ),
            (
                "V-DPDMUX-4/capture-03-step-5-status-detail@L2796",
                [
                    0x00, 0x00, 0x01, 0x00, 0x94, 0x03, 0x21, 0x0b, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                ],
                |t| sent(t, IfGetCounter(0, DpdmuxCounter::IngFrame)),
            ),
            (
                "V-DPDMUX-4/capture-03-step-5-status-detail@L2812",
                [
                    0x00, 0x00, 0x01, 0x00, 0x94, 0x03, 0x21, 0x0b, 0x00, 0x00, 0x08, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                ],
                |t| sent(t, IfGetCounter(0, DpdmuxCounter::EgrFrame)),
            ),
            (
                "V-DPDMUX-4/capture-03-step-5-status-detail@L2834",
                [
                    0x00, 0x00, 0x01, 0x00, 0x94, 0x03, 0x21, 0x0b, 0x01, 0x00, 0x05, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                ],
                |t| sent(t, IfGetCounter(1, DpdmuxCounter::IngMcastByte)),
            ),
            (
                "V-DPDMUX-4/capture-03-step-5-status-detail@L2874",
                [
                    0x00, 0x00, 0x01, 0x00, 0x94, 0x03, 0x21, 0x0b, 0x02, 0x00, 0x0b, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                ],
                |t| sent(t, IfGetCounter(2, DpdmuxCounter::IngNoBufferDiscard)),
            ),
            (
                "V-DPDMUX-4/capture-03-step-5-status-detail@L2794",
                [
                    0x00, 0x00, 0x01, 0x00, 0x94, 0x03, 0x21, 0x0a, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                ],
                |t| sent(t, GetMaxFrameLength(0)),
            ),
            (
                "V-DPDMUX-4/capture-03-step-5-status-detail@L2822",
                [
                    0x00, 0x00, 0x01, 0x00, 0x94, 0x03, 0x21, 0x0a, 0x01, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                ],
                |t| sent(t, GetMaxFrameLength(1)),
            ),
            (
                "V-DPDMUX-4/capture-03-step-5-status-detail@L2850",
                [
                    0x00, 0x00, 0x01, 0x00, 0x94, 0x03, 0x21, 0x0a, 0x02, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                ],
                |t| sent(t, GetMaxFrameLength(2)),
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
        // V-DPDMUX-4/capture-03-step-5-status-detail@L2789, the corpus's one
        // distinct answer: params 0..8, then the id and options words.
        let mut declared = [0xa5; 32];
        declared[..8].copy_from_slice(&[0x02, 0x00, 0x02, 0x00, 0x00, 0x04, 0x00, 0x00]);
        declared[16..20].copy_from_slice(&[0x00, 0x00, 0x00, 0x00]);
        declared[24..].copy_from_slice(&[0x02, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00]);
        assert_eq!(
            GetAttributes::decode(&answer_with(0, &declared)),
            DpdmuxAttributes {
                method: 2,
                manip: 0,
                num_ifs: 2,
                mem_size: 1024,
                default_if: 0,
                id: 0,
                options: 2,
            }
        );
    }

    #[test]
    fn if_get_counter_decodes_the_captured_value() {
        let fixtures = [
            (
                "V-DPDMUX-4/capture-03-step-5-status-detail@L2813",
                [0x08, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00],
                8,
            ),
            (
                "V-DPDMUX-4/capture-03-step-5-status-detail@L2815",
                [0x96, 0x02, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00],
                662,
            ),
            (
                "V-DPDMUX-4/capture-03-step-5-status-detail@L2827",
                [0x1e, 0x04, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00],
                1054,
            ),
        ];
        for (evidence, declared, value) in fixtures {
            assert_eq!(
                IfGetCounter::decode(&answer_with(8, &declared)),
                value,
                "{evidence}"
            );
        }
        // Synthetic: no capture sets the high word; this pins the le64 read across it.
        let wide = [0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08];
        assert_eq!(
            IfGetCounter::decode(&answer_with(8, &wide)),
            0x0807_0605_0403_0201
        );
    }

    #[test]
    fn get_max_frame_length_decodes_the_captured_length() {
        let fixtures = [
            "V-DPDMUX-4/capture-03-step-5-status-detail@L2795",
            "V-DPDMUX-4/capture-03-step-5-status-detail@L2823",
            "V-DPDMUX-4/capture-03-step-5-status-detail@L2851",
        ];
        for evidence in fixtures {
            assert_eq!(
                GetMaxFrameLength::decode(&answer_with(0, &[0x00, 0x06])),
                1536,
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
        // V-DPDMUX-4/capture-03-step-5-status-detail@L2815.
        let declared = [0x96, 0x02, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00];
        let mut carrier = Answering(answer_with(8, &declared));
        let mut handle = Handle::<Dpdmux>::open(&mut carrier, 0).unwrap().unwrap();
        let value = handle
            .send(&mut carrier, IfGetCounter(0, DpdmuxCounter::EgrByte))
            .unwrap()
            .unwrap();
        assert_eq!(value, 662);
        handle.close(&mut carrier).unwrap().unwrap();
    }

    #[test]
    fn api_version_matches_the_captured_frames() {
        let fixtures: [(&str, [u8; 64]); 2] = [
            (
                "V-DPDMUX-4/capture-03-step-5-status-detail@L2790",
                [
                    0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x61, 0xa0, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                ],
            ),
            (
                "V-DPDMUX-4/capture-04-step-6-idempotent-ensure@L12714",
                [
                    0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x61, 0xa0, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                ],
            ),
        ];
        for (at, captured) in fixtures {
            let mut recorder = Recorder {
                token: 0,
                sent: Vec::new(),
            };
            Dpdmux::api_version(&mut recorder).unwrap().unwrap();
            assert_eq!(recorder.sent, [Frame(captured)], "{at}");
        }
    }

    /// evidence `V-DPDMUX-4/capture-03-step-5-status-detail@L2791`.
    const GET_API_VERSION_ANSWER: [u8; 64] = [
        0xd0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x61, 0xa0, 0x06, 0x00, 0x0a, 0x00, 0x00, 0x00, 0x00,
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
            Dpdmux::api_version(&mut CapturedAnswer).unwrap().unwrap(),
            ApiVersion {
                major: 6,
                minor: 10
            }
        );
    }
}
