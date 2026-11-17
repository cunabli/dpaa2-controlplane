//! The dpsw family: its handle marker, its token-scoped verbs, and its
//! token-0 API-version query (mc-portal-backend design D1, D3, D12). Ids and
//! operand layouts mirror `restool/mc_v10/fsl_dpsw_cmd.h`; create and destroy
//! ride the dprc token, so they live in [`crate::families::dprc`].

use crate::core::frame::{CommandId, Frame, McStatus};
use crate::core::handle::{Carrier, Family, answer, sealed};
use crate::core::portal::{ApiVersion, TransportRefusal};
use crate::core::verb::{Capabilities, family_verbs};

/// The dpsw family marker.
#[derive(Debug)]
pub enum Dpsw {}

impl sealed::Sealed for Dpsw {}

impl Family for Dpsw {
    /// `DPSW_CMDID_OPEN` (`restool/mc_v10/fsl_dpsw_cmd.h`).
    const OPEN: CommandId = CommandId::v1(0x802);
    const NAME: &'static str = "dpsw";
}

/// `DPSW_CMDID_GET_API_VERSION` (`restool/mc_v10/fsl_dpsw_cmd.h`).
const COMMAND_ID_GET_API_VERSION: CommandId = CommandId::v1(0xa02);

impl Dpsw {
    /// Send `GET_API_VERSION` (token 0, no params, as `dpsw_get_api_version`
    /// in `restool/mc_v10/dpsw.c` sends it) and decode `struct
    /// dpsw_rsp_get_api_version`: le16 major at params byte 0, minor at 2.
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

/// `struct dpsw_rsp_get_attr` (`restool/mc_v10/fsl_dpsw_cmd.h`:142), read as
/// `dpsw_get_attributes` reads it (`restool/mc_v10/dpsw.c`:325-340).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DpswAttributes {
    /// Number of interfaces, le16 at params byte 0.
    pub num_ifs: u16,
    /// Maximum FDBs, params byte 2.
    pub max_fdbs: u8,
    /// FDBs in use, params byte 3.
    pub num_fdbs: u8,
    /// Maximum VLANs, le16 at params byte 4.
    pub max_vlans: u16,
    /// VLANs in use, le16 at params byte 6.
    pub num_vlans: u16,
    /// Maximum entries per FDB, le16 at params byte 8.
    pub max_fdb_entries: u16,
    /// FDB aging time in seconds, le16 at params byte 10.
    pub fdb_aging_time: u16,
    /// The dpsw object id, le32 at params byte 12.
    pub id: u32,
    /// The memory size, le16 at params byte 16.
    pub mem_size: u16,
    /// Maximum multicast groups per FDB, le16 at params byte 18.
    pub max_fdb_mc_groups: u16,
    /// Maximum meters per interface, params byte 20.
    pub max_meters_per_if: u8,
    /// The raw component-type byte at params 21; only its low nibble is
    /// defined, read by [`DpswAttributes::component`].
    pub component_type: u8,
    /// The raw replicator byte at params 22: flooding in the low nibble,
    /// broadcast in the high one.
    pub repl_cfg: u8,
    /// The raw `DPSW_OPT_*` mask (`restool/mc_v10/fsl_dpsw.h`), le64 at params byte 24.
    pub options: u64,
}

impl DpswAttributes {
    /// `enum dpsw_component_type` (`restool/mc_v10/fsl_dpsw.h`), raw:
    /// `DPSW_COMPONENT_TYPE_SHIFT` 0, size 4 (`restool/mc_v10/fsl_dpsw_cmd.h`:84-85).
    #[must_use]
    pub fn component(&self) -> u8 {
        self.component_type & 0x0f
    }

    /// `enum dpsw_flooding_cfg` (`restool/mc_v10/fsl_dpsw.h`), raw:
    /// `DPSW_FLOODING_CFG_SHIFT` 0, size 4 (`restool/mc_v10/fsl_dpsw_cmd.h`:87-88).
    #[must_use]
    pub fn flooding(&self) -> u8 {
        self.repl_cfg & 0x0f
    }

    /// `enum dpsw_broadcast_cfg` (`restool/mc_v10/fsl_dpsw.h`), raw:
    /// `DPSW_BROADCAST_CFG_SHIFT` 4, size 4 (`restool/mc_v10/fsl_dpsw_cmd.h`:90-91).
    #[must_use]
    pub fn broadcast(&self) -> u8 {
        self.repl_cfg >> 4
    }
}

/// An interface's taildrop: `struct dpsw_rsp_get_taildrop`
/// (`restool/mc_v10/fsl_dpsw_cmd.h`:193), read as `dpsw_if_get_taildrop` reads
/// it (`restool/mc_v10/dpsw.c`:437-439). The `if_id` at params 4 echoes the
/// command and is not read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DpswTaildrop {
    /// The raw `oal_en` word, le16 at params byte 8; bit 0 is the enable,
    /// read by [`DpswTaildrop::enabled`].
    pub oal_en: u16,
    /// `enum dpsw_cngs_unit` (`restool/mc_v10/fsl_dpsw.h`), raw, params byte 10.
    pub units: u8,
    /// The threshold in `units`, le32 at params byte 12.
    pub threshold: u32,
}

impl DpswTaildrop {
    /// Whether taildrop is enabled: `DPSW_ENABLE_SHIFT` 0, size 1
    /// (`restool/mc_v10/fsl_dpsw_cmd.h`:118-119).
    #[must_use]
    pub fn enabled(&self) -> bool {
        self.oal_en & 0x1 != 0
    }
}

// The allowlisted, board-captured token-scoped dpsw verbs (descriptor IR
// allowlist rows, dpsw; ADR-0026). dpaa2-mc consumes all four answers
// (`docs/findings/mc-response-surface.md` §2.4). Response layouts read from
// the pinned restool tag `lf-6.6.52-2.2.0` (mc-portal-backend design D12).
family_verbs! {
    family Dpsw;

    /// `DPSW_CMDID_GET_ATTR` (`DPSW_CMD_V2`), no operands.
    GetAttributes as "get_attr" = CommandId::versioned(0x004, 2), Capabilities::NONE => DpswAttributes {
        encode |_, _frame| {}
        decode_operands |_frame| { Some(Self) }
        decode |response| {
            DpswAttributes {
                num_ifs: response.param_u16(0),
                max_fdbs: response.param_u8(2),
                num_fdbs: response.param_u8(3),
                max_vlans: response.param_u16(4),
                num_vlans: response.param_u16(6),
                max_fdb_entries: response.param_u16(8),
                fdb_aging_time: response.param_u16(10),
                id: response.param_u32(12),
                mem_size: response.param_u16(16),
                max_fdb_mc_groups: response.param_u16(18),
                max_meters_per_if: response.param_u8(20),
                component_type: response.param_u8(21),
                repl_cfg: response.param_u8(22),
                options: response.param_u64(24),
            }
        }
    }

    /// `DPSW_CMDID_IF_GET_COUNTER` (`DPSW_CMD_V2`); operands: the interface
    /// index and the counter, `struct dpsw_cmd_if_get_counter` `if_id` at
    /// params 0, type at 2 (`DPSW_COUNTER_TYPE`, 5 bits). The value is the le64
    /// at params byte 8 of `struct dpsw_rsp_if_get_counter`
    /// (`restool/mc_v10/fsl_dpsw_cmd.h`:213; `restool/mc_v10/dpsw.c`:482).
    IfGetCounter(pub u16, pub DpswCounter) as "if_get_counter" = CommandId::versioned(0x034, 2), Capabilities::NONE => u64 {
        encode |IfGetCounter(interface, counter), frame| {
            frame.set_param_u16(0, *interface);
            frame.set_param_u8(2, *counter as u8);
        }
        decode_operands |frame| {
            Some(IfGetCounter(frame.param_u16(0), DpswCounter::from_code(frame.param_u8(2))?))
        }
        decode |response| { response.param_u64(8) }
    }

    /// `DPSW_CMDID_IF_GET_TAILDROP`; the operand is the interface index,
    /// `struct dpsw_cmd_get_taildrop` `if_id` at params 4. Omitted, encoded
    /// zero: `tc` (always 0 in the captures).
    IfGetTaildrop(pub u16) as "if_get_taildrop" = CommandId::v1(0x0a9), Capabilities::NET_ADMIN => DpswTaildrop {
        encode |IfGetTaildrop(interface), frame| {
            frame.set_param_u16(4, *interface);
        }
        decode_operands |frame| { Some(IfGetTaildrop(frame.param_u16(4))) }
        decode |response| {
            DpswTaildrop {
                oal_en: response.param_u16(8),
                units: response.param_u8(10),
                threshold: response.param_u32(12),
            }
        }
    }

    /// `DPSW_CMDID_IF_GET_MAX_FRAME_LENGTH`; the operand is the interface
    /// index, `struct dpsw_cmd_if_get_max_frame_length` `if_id` at params 0.
    /// The length is the le16 at params byte 2 of `struct
    /// dpsw_rsp_if_get_max_frame_length` (`restool/mc_v10/fsl_dpsw_cmd.h`:222;
    /// `restool/mc_v10/dpsw.c`:521).
    IfGetMaxFrameLength(pub u16) as "if_get_max_frame_length" = CommandId::v1(0x045), Capabilities::NONE => u16 {
        encode |IfGetMaxFrameLength(interface), frame| {
            frame.set_param_u16(0, *interface);
        }
        decode_operands |frame| { Some(IfGetMaxFrameLength(frame.param_u16(0))) }
        decode |response| { response.param_u16(2) }
    }
}

/// A dpsw interface counter, mirroring `enum dpsw_counter`
/// (`restool/mc_v10/fsl_dpsw.h`, which documents each counter).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum DpswCounter {
    /// `DPSW_CNT_ING_FRAME`.
    IngFrame = 0x0,
    /// `DPSW_CNT_ING_BYTE`.
    IngByte = 0x1,
    /// `DPSW_CNT_ING_FLTR_FRAME`.
    IngFltrFrame = 0x2,
    /// `DPSW_CNT_ING_FRAME_DISCARD`.
    IngFrameDiscard = 0x3,
    /// `DPSW_CNT_ING_MCAST_FRAME`.
    IngMcastFrame = 0x4,
    /// `DPSW_CNT_ING_MCAST_BYTE`.
    IngMcastByte = 0x5,
    /// `DPSW_CNT_ING_BCAST_FRAME`.
    IngBcastFrame = 0x6,
    /// `DPSW_CNT_ING_BCAST_BYTES`.
    IngBcastBytes = 0x7,
    /// `DPSW_CNT_EGR_FRAME`.
    EgrFrame = 0x8,
    /// `DPSW_CNT_EGR_BYTE`.
    EgrByte = 0x9,
    /// `DPSW_CNT_EGR_FRAME_DISCARD`.
    EgrFrameDiscard = 0xa,
    /// `DPSW_CNT_EGR_STP_FRAME_DISCARD`.
    EgrStpFrameDiscard = 0xb,
    /// `DPSW_CNT_ING_NO_BUFFER_DISCARD`.
    IngNoBufferDiscard = 0xc,
}

impl DpswCounter {
    /// Every counter, for the byte-to-counter operand decode.
    const ALL: [Self; 13] = [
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
        Self::EgrStpFrameDiscard,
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

    /// Open dpsw `id` under `token`, run `send` on the handle, close, and
    /// return every frame the handle sent.
    fn session(
        id: u32,
        token: u16,
        send: impl FnOnce(&mut Handle<Dpsw>, &mut Recorder),
    ) -> Vec<Frame> {
        let mut recorder = Recorder {
            token,
            sent: Vec::new(),
        };
        let mut handle = Handle::<Dpsw>::open(&mut recorder, id).unwrap().unwrap();
        send(&mut handle, &mut recorder);
        handle.close(&mut recorder).unwrap().unwrap();
        recorder.sent
    }

    /// The frame `verb` sends inside a dpsw session under `token`.
    fn sent<C: Verb<Family = Dpsw> + core::fmt::Debug + PartialEq>(token: u16, verb: C) -> Frame {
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
        let fixtures: [(&str, [u8; 64]); 3] = [
            (
                "V-DPSW-2/capture-03-DPSW-I3-I9--pre-bind-dpsw-info--reset-scope-BEFORE----bou@L222",
                [
                    0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x21, 0x80, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                ],
            ),
            (
                "V-DPSW-2/capture-07-FDB-budget--dpsw.md-unknown-6--create-visible-half---a-ti@L664",
                [
                    0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x21, 0x80, 0x01, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                ],
            ),
            (
                "V-DPSW-2/capture-08-FDB-budget--dpsw.md-unknown-6--bind-outcome-half---a-spli@L146",
                [
                    0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x21, 0x80, 0x02, 0x00, 0x00, 0x00, 0x00,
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
                "V-DPSW-2/capture-03-DPSW-I3-I9--pre-bind-dpsw-info--reset-scope-BEFORE----bou@L292",
                [
                    0x00, 0x00, 0x01, 0x00, 0x09, 0x02, 0x01, 0x80, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                ],
            ),
            (
                "V-DPSW-2/capture-05-DPSW-I4-reset-scope--post-bind-dpsw-info--reset-scope-AFT@L296",
                [
                    0x00, 0x00, 0x01, 0x00, 0x09, 0x01, 0x01, 0x80, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                ],
            ),
            (
                "V-DPSW-2/capture-07-FDB-budget--dpsw.md-unknown-6--create-visible-half---a-ti@L798",
                [
                    0x00, 0x00, 0x01, 0x00, 0x0c, 0x00, 0x01, 0x80, 0x00, 0x00, 0x00, 0x00, 0x00,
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
                "V-DPSW-2/capture-03-DPSW-I3-I9--pre-bind-dpsw-info--reset-scope-BEFORE----bou@L224",
                [
                    0x00, 0x00, 0x01, 0x00, 0x09, 0x02, 0x42, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                ],
                |t| sent(t, GetAttributes),
            ),
            (
                "V-DPSW-2/capture-05-DPSW-I4-reset-scope--post-bind-dpsw-info--reset-scope-AFT@L228",
                [
                    0x00, 0x00, 0x01, 0x00, 0x09, 0x01, 0x42, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                ],
                |t| sent(t, GetAttributes),
            ),
            (
                "V-DPSW-2/capture-03-DPSW-I3-I9--pre-bind-dpsw-info--reset-scope-BEFORE----bou@L234",
                [
                    0x00, 0x00, 0x01, 0x00, 0x09, 0x02, 0x42, 0x03, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                ],
                |t| sent(t, IfGetCounter(0, DpswCounter::IngFrame)),
            ),
            (
                "V-DPSW-2/capture-03-DPSW-I3-I9--pre-bind-dpsw-info--reset-scope-BEFORE----bou@L280",
                [
                    0x00, 0x00, 0x01, 0x00, 0x09, 0x02, 0x42, 0x03, 0x01, 0x00, 0x07, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                ],
                |t| sent(t, IfGetCounter(1, DpswCounter::IngBcastBytes)),
            ),
            (
                "V-DPSW-2/capture-07-FDB-budget--dpsw.md-unknown-6--create-visible-half---a-ti@L758",
                [
                    0x00, 0x00, 0x01, 0x00, 0x0c, 0x00, 0x42, 0x03, 0x02, 0x00, 0x09, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                ],
                |t| sent(t, IfGetCounter(2, DpswCounter::EgrByte)),
            ),
            (
                "V-DPSW-2/capture-07-FDB-budget--dpsw.md-unknown-6--create-visible-half---a-ti@L796",
                [
                    0x00, 0x00, 0x01, 0x00, 0x0c, 0x00, 0x42, 0x03, 0x03, 0x00, 0x0c, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                ],
                |t| sent(t, IfGetCounter(3, DpswCounter::IngNoBufferDiscard)),
            ),
            (
                "V-DPSW-2/capture-03-DPSW-I3-I9--pre-bind-dpsw-info--reset-scope-BEFORE----bou@L230",
                [
                    0x00, 0x00, 0x01, 0x00, 0x09, 0x02, 0x91, 0x0a, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                ],
                |t| sent(t, IfGetTaildrop(0)),
            ),
            (
                "V-DPSW-2/capture-03-DPSW-I3-I9--pre-bind-dpsw-info--reset-scope-BEFORE----bou@L262",
                [
                    0x00, 0x00, 0x01, 0x00, 0x09, 0x02, 0x91, 0x0a, 0x00, 0x00, 0x00, 0x00, 0x01,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                ],
                |t| sent(t, IfGetTaildrop(1)),
            ),
            (
                "V-DPSW-2/capture-07-FDB-budget--dpsw.md-unknown-6--create-visible-half---a-ti@L768",
                [
                    0x00, 0x00, 0x01, 0x00, 0x0c, 0x00, 0x91, 0x0a, 0x00, 0x00, 0x00, 0x00, 0x03,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                ],
                |t| sent(t, IfGetTaildrop(3)),
            ),
            (
                "V-DPSW-2/capture-03-DPSW-I3-I9--pre-bind-dpsw-info--reset-scope-BEFORE----bou@L232",
                [
                    0x00, 0x00, 0x01, 0x00, 0x09, 0x02, 0x51, 0x04, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                ],
                |t| sent(t, IfGetMaxFrameLength(0)),
            ),
            (
                "V-DPSW-2/capture-07-FDB-budget--dpsw.md-unknown-6--create-visible-half---a-ti@L738",
                [
                    0x00, 0x00, 0x01, 0x00, 0x0c, 0x00, 0x51, 0x04, 0x02, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                ],
                |t| sent(t, IfGetMaxFrameLength(2)),
            ),
            (
                "V-DPSW-2/capture-07-FDB-budget--dpsw.md-unknown-6--create-visible-half---a-ti@L770",
                [
                    0x00, 0x00, 0x01, 0x00, 0x0c, 0x00, 0x51, 0x04, 0x03, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                ],
                |t| sent(t, IfGetMaxFrameLength(3)),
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
        let fixtures: [(&str, [u8; 32], DpswAttributes); 2] = [
            (
                "V-DPSW-2/capture-07-FDB-budget--dpsw.md-unknown-6--create-visible-half---a-ti@L667",
                [
                    0x04, 0x00, 0x04, 0x01, 0x08, 0x00, 0x01, 0x00, 0x04, 0x00, 0x00, 0x01, 0x01,
                    0x00, 0x00, 0x00, 0x00, 0x06, 0x08, 0x00, 0x04, 0x00, 0x11, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                ],
                DpswAttributes {
                    num_ifs: 4,
                    max_fdbs: 4,
                    num_fdbs: 1,
                    max_vlans: 8,
                    num_vlans: 1,
                    max_fdb_entries: 4,
                    fdb_aging_time: 256,
                    id: 1,
                    mem_size: 1536,
                    max_fdb_mc_groups: 8,
                    max_meters_per_if: 4,
                    component_type: 0,
                    repl_cfg: 0x11,
                    options: 0,
                },
            ),
            (
                "V-DPSW-5/capture-06-step-5-idempotence@L6999",
                [
                    0x02, 0x00, 0x02, 0x02, 0x10, 0x00, 0x02, 0x00, 0x00, 0x02, 0x2c, 0x01, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x03, 0x20, 0x00, 0x04, 0x00, 0x11, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                ],
                DpswAttributes {
                    num_ifs: 2,
                    max_fdbs: 2,
                    num_fdbs: 2,
                    max_vlans: 16,
                    num_vlans: 2,
                    max_fdb_entries: 512,
                    fdb_aging_time: 300,
                    id: 0,
                    mem_size: 768,
                    max_fdb_mc_groups: 32,
                    max_meters_per_if: 4,
                    component_type: 0,
                    repl_cfg: 0x11,
                    options: 0,
                },
            ),
        ];
        for (evidence, mut declared, attributes) in fixtures {
            // The pad at params 23 is undeclared: poison it too.
            declared[23] = 0xa5;
            let decoded = GetAttributes::decode(&answer_with(0, &declared));
            assert_eq!(decoded, attributes, "{evidence}");
            // DPSW_FLOODING_PER_FDB and DPSW_BROADCAST_PER_FDB, C_VLAN component.
            assert_eq!(
                (decoded.component(), decoded.flooding(), decoded.broadcast()),
                (0, 1, 1),
                "{evidence}"
            );
        }
    }

    #[test]
    fn if_get_taildrop_decodes_the_captured_fields() {
        // V-DPSW-2/capture-03-DPSW-I3-I9--pre-bind-dpsw-info--reset-scope-BEFORE----bou@L231;
        // declared bytes from params 8 (oal_en) through the threshold's end at 16.
        let declared = [0x00, 0x00, 0x02, 0x00, 0xc0, 0x00, 0x00, 0x00];
        let taildrop = IfGetTaildrop::decode(&answer_with(8, &declared));
        assert_eq!(
            taildrop,
            DpswTaildrop {
                oal_en: 0,
                units: 2,
                threshold: 192,
            }
        );
        assert!(!taildrop.enabled());
        // Synthetic: no capture enables taildrop; this pins the enable bit.
        let enabled = [0x01, 0x00, 0x02, 0x00, 0xc0, 0x00, 0x00, 0x00];
        assert!(IfGetTaildrop::decode(&answer_with(8, &enabled)).enabled());
    }

    #[test]
    fn if_get_max_frame_length_decodes_the_captured_length() {
        let fixtures = [
            "V-DPSW-2/capture-03-DPSW-I3-I9--pre-bind-dpsw-info--reset-scope-BEFORE----bou@L233",
            "V-DPSW-2/capture-07-FDB-budget--dpsw.md-unknown-6--create-visible-half---a-ti@L739",
        ];
        for evidence in fixtures {
            assert_eq!(
                IfGetMaxFrameLength::decode(&answer_with(2, &[0x00, 0x06])),
                1536,
                "{evidence}"
            );
        }
    }

    #[test]
    fn if_get_counter_decodes_the_captured_value() {
        // Every dpsw counter in the corpus reads zero.
        let fixtures = [
            "V-DPSW-2/capture-03-DPSW-I3-I9--pre-bind-dpsw-info--reset-scope-BEFORE----bou@L235",
            "V-DPSW-2/capture-07-FDB-budget--dpsw.md-unknown-6--create-visible-half---a-ti@L797",
        ];
        for evidence in fixtures {
            assert_eq!(
                IfGetCounter::decode(&answer_with(8, &[0x00; 8])),
                0,
                "{evidence}"
            );
        }
        // Synthetic: this pins the le64 read across both words.
        let wide = [0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08];
        assert_eq!(
            IfGetCounter::decode(&answer_with(8, &wide)),
            0x0807_0605_0403_0201
        );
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
        // V-DPSW-2/capture-03-DPSW-I3-I9--pre-bind-dpsw-info--reset-scope-BEFORE----bou@L233.
        let mut carrier = Answering(answer_with(2, &[0x00, 0x06]));
        let mut handle = Handle::<Dpsw>::open(&mut carrier, 0).unwrap().unwrap();
        let length = handle
            .send(&mut carrier, IfGetMaxFrameLength(0))
            .unwrap()
            .unwrap();
        assert_eq!(length, 1536);
        handle.close(&mut carrier).unwrap().unwrap();
    }

    #[test]
    fn api_version_matches_the_captured_frames() {
        let fixtures: [(&str, [u8; 64]); 2] = [
            (
                "V-DPSW-2/capture-03-DPSW-I3-I9--pre-bind-dpsw-info--reset-scope-BEFORE----bou@L226",
                [
                    0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x21, 0xa0, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                ],
            ),
            (
                "V-DPSW-2/capture-05-DPSW-I4-reset-scope--post-bind-dpsw-info--reset-scope-AFT@L230",
                [
                    0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x21, 0xa0, 0x00, 0x00, 0x00, 0x00, 0x00,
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
            Dpsw::api_version(&mut recorder).unwrap().unwrap();
            assert_eq!(recorder.sent, [Frame(captured)], "{at}");
        }
    }

    /// evidence `V-DPSW-2/capture-03-DPSW-I3-I9--pre-bind-dpsw-info--reset-scope-BEFORE----bou@L227`.
    const GET_API_VERSION_ANSWER: [u8; 64] = [
        0xf8, 0x00, 0x00, 0x00, 0x00, 0x00, 0x21, 0xa0, 0x08, 0x00, 0x0d, 0x00, 0x00, 0x00, 0x00,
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
            Dpsw::api_version(&mut CapturedAnswer).unwrap().unwrap(),
            ApiVersion {
                major: 8,
                minor: 13
            }
        );
    }
}
