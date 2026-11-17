//! The dpmac family: its handle marker, its token-scoped verbs, and its
//! token-0 API-version query (mc-portal-backend design D1, D3, D12). Command ids
//! and operand layouts mirror `restool/mc_v10/fsl_dpmac_cmd.h`; the encode
//! fixtures below are byte-diffed against banked board captures.

use crate::core::frame::{CommandId, Frame, McStatus};
use crate::core::handle::{Carrier, Family, answer, sealed};
use crate::core::portal::{ApiVersion, TransportRefusal};
use crate::core::verb::{Capabilities, family_verbs};

/// The dpmac family marker.
#[derive(Debug)]
pub enum Dpmac {}

impl sealed::Sealed for Dpmac {}

impl Family for Dpmac {
    /// `DPMAC_CMDID_OPEN` (`restool/mc_v10/fsl_dpmac_cmd.h`).
    const OPEN: CommandId = CommandId::v1(0x80c);
    const NAME: &'static str = "dpmac";
}

/// `DPMAC_CMDID_GET_API_VERSION` (`restool/mc_v10/fsl_dpmac_cmd.h`).
const COMMAND_ID_GET_API_VERSION: CommandId = CommandId::v1(0xa0c);

impl Dpmac {
    /// Send `GET_API_VERSION` (token 0, no params, as `dpmac_get_api_version`
    /// in `restool/mc_v10/dpmac.c` sends it) and decode `struct
    /// dpmac_rsp_get_api_version`: le16 major at params byte 0, minor at 2.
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

/// `struct dpmac_rsp_get_attributes` (`restool/mc_v10/fsl_dpmac_cmd.h`:96).
/// `eth_if` and `link_type` stay raw bytes so an out-of-enum value is kept,
/// not refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DpmacAttributes {
    /// `enum dpmac_eth_if` (`restool/mc_v9/fsl_dpmac.h`), params byte 0.
    pub eth_if: u8,
    /// `enum dpmac_link_type` (`restool/mc_v9/fsl_dpmac.h`), params byte 1.
    pub link_type: u8,
    /// The dpmac object id, le16 at params byte 2.
    pub id: u16,
    /// The maximum rate in Mbps, le32 at params byte 4.
    pub max_rate: u32,
}

// The allowlisted token-scoped dpmac verbs (descriptor IR whitelist rows,
// dpmac; ADR-0026). No IRQ, create, or destroy verb is representable
// (ADR-0021). Response layouts read from the pinned restool tag
// `lf-6.6.52-2.2.0` (mc-portal-backend design D12).
family_verbs! {
    family Dpmac;

    /// `DPMAC_CMDID_GET_ATTR`, no operands (`restool/mc_v10/fsl_dpmac_cmd.h`).
    GetAttributes as "get_attr" = CommandId::v1(0x004), Capabilities::NONE => DpmacAttributes {
        encode |_, _frame| {}
        decode_operands |_frame| { Some(Self) }
        decode |response| {
            DpmacAttributes {
                eth_if: response.param_u8(0),
                link_type: response.param_u8(1),
                id: response.param_u16(2),
                max_rate: response.param_u32(4),
            }
        }
    }

    /// `DPMAC_CMDID_GET_MAC_ADDR`, no operands (`restool/mc_v10/fsl_dpmac_cmd.h`).
    /// The readback is the MAC in display order: `struct dpmac_rsp_get_mac_addr`
    /// holds it reversed at params byte 2 (`restool/mc_v10/fsl_dpmac_cmd.h`:117),
    /// and `dpmac_get_mac_addr_v10` reads `mac_addr[5 - i] = rsp->mac_addr[i]`
    /// (`restool/mc_v10/dpmac.c`:416-417, tag `lf-6.6.52-2.2.0`).
    GetMacAddr as "get_mac_addr" = CommandId::v1(0x0c5), Capabilities::NONE => [u8; 6] {
        encode |_, _frame| {}
        decode_operands |_frame| { Some(Self) }
        decode |response| {
            let mut mac = [0; 6];
            for (i, byte) in mac.iter_mut().rev().enumerate() {
                *byte = response.param_u8(2 + i);
            }
            mac
        }
    }

    /// `DPMAC_CMDID_GET_COUNTER`; the counter type is params byte 0 of `struct
    /// dpmac_cmd_get_counter` (`restool/mc_v10/fsl_dpmac_cmd.h`:103). The value
    /// is the le64 at params byte 8 of `struct dpmac_rsp_get_counter`
    /// (`restool/mc_v10/fsl_dpmac_cmd.h`:107); byte 0 of the answer echoes the
    /// counter type and is not read.
    GetCounter(pub DpmacCounter) as "get_counter" = CommandId::v1(0x0c4), Capabilities::NONE => u64 {
        encode |GetCounter(counter), frame| {
            frame.set_param_u8(0, *counter as u8);
        }
        decode_operands |frame| { Some(GetCounter(DpmacCounter::from_code(frame.param_u8(0))?)) }
        decode |response| {
            response.param_u64(8)
        }
    }
}

/// A dpmac counter type, mirroring `enum dpmac_counter` in declaration order
/// (`restool/mc_v10/fsl_dpmac.h`, which documents each counter).
/// Post-pin vendor reference: that 62-id enum is checkout 76e9a62; the pinned
/// tag defines ids 0..=27 (`restool/mc_v9/fsl_dpmac.h`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum DpmacCounter {
    /// `DPMAC_CNT_ING_FRAME_64`.
    IngFrame64,
    /// `DPMAC_CNT_ING_FRAME_127`.
    IngFrame127,
    /// `DPMAC_CNT_ING_FRAME_255`.
    IngFrame255,
    /// `DPMAC_CNT_ING_FRAME_511`.
    IngFrame511,
    /// `DPMAC_CNT_ING_FRAME_1023`.
    IngFrame1023,
    /// `DPMAC_CNT_ING_FRAME_1518`.
    IngFrame1518,
    /// `DPMAC_CNT_ING_FRAME_1519_MAX`.
    IngFrame1519Max,
    /// `DPMAC_CNT_ING_FRAG`.
    IngFrag,
    /// `DPMAC_CNT_ING_JABBER`.
    IngJabber,
    /// `DPMAC_CNT_ING_FRAME_DISCARD`.
    IngFrameDiscard,
    /// `DPMAC_CNT_ING_ALIGN_ERR`.
    IngAlignErr,
    /// `DPMAC_CNT_EGR_UNDERSIZED`.
    EgrUndersized,
    /// `DPMAC_CNT_ING_OVERSIZED`.
    IngOversized,
    /// `DPMAC_CNT_ING_VALID_PAUSE_FRAME`.
    IngValidPauseFrame,
    /// `DPMAC_CNT_EGR_VALID_PAUSE_FRAME`.
    EgrValidPauseFrame,
    /// `DPMAC_CNT_ING_BYTE`.
    IngByte,
    /// `DPMAC_CNT_ING_MCAST_FRAME`.
    IngMcastFrame,
    /// `DPMAC_CNT_ING_BCAST_FRAME`.
    IngBcastFrame,
    /// `DPMAC_CNT_ING_ALL_FRAME`.
    IngAllFrame,
    /// `DPMAC_CNT_ING_UCAST_FRAME`.
    IngUcastFrame,
    /// `DPMAC_CNT_ING_ERR_FRAME`.
    IngErrFrame,
    /// `DPMAC_CNT_EGR_BYTE`.
    EgrByte,
    /// `DPMAC_CNT_EGR_MCAST_FRAME`.
    EgrMcastFrame,
    /// `DPMAC_CNT_EGR_BCAST_FRAME`.
    EgrBcastFrame,
    /// `DPMAC_CNT_EGR_UCAST_FRAME`.
    EgrUcastFrame,
    /// `DPMAC_CNT_EGR_ERR_FRAME`.
    EgrErrFrame,
    /// `DPMAC_CNT_ING_GOOD_FRAME`.
    IngGoodFrame,
    /// `DPMAC_CNT_EGR_GOOD_FRAME`.
    EgrGoodFrame,
    /// `DPMAC_CNT_EGR_FRAME_64`.
    EgrFrame64,
    /// `DPMAC_CNT_EGR_FRAME_127`.
    EgrFrame127,
    /// `DPMAC_CNT_EGR_FRAME_255`.
    EgrFrame255,
    /// `DPMAC_CNT_EGR_FRAME_511`.
    EgrFrame511,
    /// `DPMAC_CNT_EGR_FRAME_1023`.
    EgrFrame1023,
    /// `DPMAC_CNT_EGR_FRAME_1518`.
    EgrFrame1518,
    /// `DPMAC_CNT_EGR_FRAME_1519_MAX`.
    EgrFrame1519Max,
    /// `DPMAC_CNT_ING_ALL_BYTE`.
    IngAllByte,
    /// `DPMAC_CNT_ING_FCS_ERR`.
    IngFcsErr,
    /// `DPMAC_CNT_ING_VLAN_FRAME`.
    IngVlanFrame,
    /// `DPMAC_CNT_ING_UNDERSIZED`.
    IngUndersized,
    /// `DPMAC_CNT_ING_CONTROL_FRAME`.
    IngControlFrame,
    /// `DPMAC_CNT_ING_FRAME_DISCARD_NOT_TRUNC`.
    IngFrameDiscardNotTrunc,
    /// `DPMAC_CNT_EGR_ALL_BYTE`.
    EgrAllByte,
    /// `DPMAC_CNT_EGR_FCS_ERR`.
    EgrFcsErr,
    /// `DPMAC_CNT_EGR_VLAN_FRAME`.
    EgrVlanFrame,
    /// `DPMAC_CNT_EGR_ALL_FRAME`.
    EgrAllFrame,
    /// `DPMAC_CNT_EGR_CONTROL_FRAME`.
    EgrControlFrame,
    /// `DPMAC_CNT_ING_PFC0`.
    IngPfc0,
    /// `DPMAC_CNT_ING_PFC1`.
    IngPfc1,
    /// `DPMAC_CNT_ING_PFC2`.
    IngPfc2,
    /// `DPMAC_CNT_ING_PFC3`.
    IngPfc3,
    /// `DPMAC_CNT_ING_PFC4`.
    IngPfc4,
    /// `DPMAC_CNT_ING_PFC5`.
    IngPfc5,
    /// `DPMAC_CNT_ING_PFC6`.
    IngPfc6,
    /// `DPMAC_CNT_ING_PFC7`.
    IngPfc7,
    /// `DPMAC_CNT_EGR_PFC0`.
    EgrPfc0,
    /// `DPMAC_CNT_EGR_PFC1`.
    EgrPfc1,
    /// `DPMAC_CNT_EGR_PFC2`.
    EgrPfc2,
    /// `DPMAC_CNT_EGR_PFC3`.
    EgrPfc3,
    /// `DPMAC_CNT_EGR_PFC4`.
    EgrPfc4,
    /// `DPMAC_CNT_EGR_PFC5`.
    EgrPfc5,
    /// `DPMAC_CNT_EGR_PFC6`.
    EgrPfc6,
    /// `DPMAC_CNT_EGR_PFC7`.
    EgrPfc7,
}

impl DpmacCounter {
    /// Every counter, for the byte-to-counter operand decode.
    const ALL: [Self; 62] = [
        Self::IngFrame64,
        Self::IngFrame127,
        Self::IngFrame255,
        Self::IngFrame511,
        Self::IngFrame1023,
        Self::IngFrame1518,
        Self::IngFrame1519Max,
        Self::IngFrag,
        Self::IngJabber,
        Self::IngFrameDiscard,
        Self::IngAlignErr,
        Self::EgrUndersized,
        Self::IngOversized,
        Self::IngValidPauseFrame,
        Self::EgrValidPauseFrame,
        Self::IngByte,
        Self::IngMcastFrame,
        Self::IngBcastFrame,
        Self::IngAllFrame,
        Self::IngUcastFrame,
        Self::IngErrFrame,
        Self::EgrByte,
        Self::EgrMcastFrame,
        Self::EgrBcastFrame,
        Self::EgrUcastFrame,
        Self::EgrErrFrame,
        Self::IngGoodFrame,
        Self::EgrGoodFrame,
        Self::EgrFrame64,
        Self::EgrFrame127,
        Self::EgrFrame255,
        Self::EgrFrame511,
        Self::EgrFrame1023,
        Self::EgrFrame1518,
        Self::EgrFrame1519Max,
        Self::IngAllByte,
        Self::IngFcsErr,
        Self::IngVlanFrame,
        Self::IngUndersized,
        Self::IngControlFrame,
        Self::IngFrameDiscardNotTrunc,
        Self::EgrAllByte,
        Self::EgrFcsErr,
        Self::EgrVlanFrame,
        Self::EgrAllFrame,
        Self::EgrControlFrame,
        Self::IngPfc0,
        Self::IngPfc1,
        Self::IngPfc2,
        Self::IngPfc3,
        Self::IngPfc4,
        Self::IngPfc5,
        Self::IngPfc6,
        Self::IngPfc7,
        Self::EgrPfc0,
        Self::EgrPfc1,
        Self::EgrPfc2,
        Self::EgrPfc3,
        Self::EgrPfc4,
        Self::EgrPfc5,
        Self::EgrPfc6,
        Self::EgrPfc7,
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
    use crate::core::verb::{Rerender, Verb, answer_with};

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

    /// Open dpmac `id` under `token`, run `send` on the handle, close, and
    /// return every frame the handle sent.
    fn session(
        id: u32,
        token: u16,
        send: impl FnOnce(&mut Handle<Dpmac>, &mut Recorder),
    ) -> Vec<Frame> {
        let mut recorder = Recorder {
            token,
            sent: Vec::new(),
        };
        let mut handle = Handle::<Dpmac>::open(&mut recorder, id).unwrap().unwrap();
        send(&mut handle, &mut recorder);
        handle.close(&mut recorder).unwrap().unwrap();
        recorder.sent
    }

    /// The frame `verb` sends inside a dpmac session under `token`.
    fn sent<C: Verb<Family = Dpmac> + core::fmt::Debug + PartialEq>(token: u16, verb: C) -> Frame {
        let frame = session(1, token, |handle, recorder| {
            handle.send(recorder, verb).unwrap().unwrap();
        })[1];
        // The inverse, pinned against the same bytes the fixture pins the
        // encode to (bead dpaa2-controlplane-lah.21).
        assert_eq!(C::decode_operands(&frame), Some(verb));
        frame
    }

    /// evidence `V-DPSW-5/capture-02-step-1-flat-converge@L216`.
    const OPEN_DPMAC_17: [u8; 64] = [
        0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0xc1, 0x80, 0x11, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00,
    ];

    /// evidence `V-DPSW-5/capture-02-step-1-flat-converge@L300`.
    const OPEN_DPMAC_10: [u8; 64] = [
        0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0xc1, 0x80, 0x0a, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00,
    ];

    /// evidence `V-DPDMUX-4/capture-04-step-6-idempotent-ensure@L298`.
    const OPEN_DPMAC_17_DPDMUX: [u8; 64] = [
        0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0xc1, 0x80, 0x11, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00,
    ];

    /// evidence `V-DPSW-5/capture-02-step-1-flat-converge@L282`.
    const CLOSE_0111: [u8; 64] = [
        0x00, 0x00, 0x01, 0x00, 0x11, 0x01, 0x01, 0x80, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00,
    ];

    /// evidence `V-DPSW-5/capture-05-step-4-converged-dry-run@L326`.
    const CLOSE_0183: [u8; 64] = [
        0x00, 0x00, 0x01, 0x00, 0x83, 0x01, 0x01, 0x80, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00,
    ];

    /// evidence `V-DPDMUX-4/capture-04-step-6-idempotent-ensure@L364`.
    const CLOSE_0274: [u8; 64] = [
        0x00, 0x00, 0x01, 0x00, 0x74, 0x02, 0x01, 0x80, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00,
    ];

    /// evidence `V-DPSW-5/capture-02-step-1-flat-converge@L218`.
    const GET_ATTR_0111: [u8; 64] = [
        0x00, 0x00, 0x01, 0x00, 0x11, 0x01, 0x41, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00,
    ];

    /// evidence `V-DPSW-5/capture-05-step-4-converged-dry-run@L262`.
    const GET_ATTR_0183: [u8; 64] = [
        0x00, 0x00, 0x01, 0x00, 0x83, 0x01, 0x41, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00,
    ];

    /// evidence `V-DPDMUX-4/capture-04-step-6-idempotent-ensure@L300`.
    const GET_ATTR_0274: [u8; 64] = [
        0x00, 0x00, 0x01, 0x00, 0x74, 0x02, 0x41, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00,
    ];

    /// evidence `V-DPSW-5/capture-02-step-1-flat-converge@L222`.
    const GET_MAC_ADDR_0111: [u8; 64] = [
        0x00, 0x00, 0x01, 0x00, 0x11, 0x01, 0x51, 0x0c, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00,
    ];

    /// evidence `V-DPSW-5/capture-05-step-4-converged-dry-run@L266`.
    const GET_MAC_ADDR_0183: [u8; 64] = [
        0x00, 0x00, 0x01, 0x00, 0x83, 0x01, 0x51, 0x0c, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00,
    ];

    /// evidence `V-DPDMUX-4/capture-04-step-6-idempotent-ensure@L304`.
    const GET_MAC_ADDR_0274: [u8; 64] = [
        0x00, 0x00, 0x01, 0x00, 0x74, 0x02, 0x51, 0x0c, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00,
    ];

    /// evidence `V-DPSW-5/capture-02-step-1-flat-converge@L240`.
    const GET_COUNTER_ING_FRAME_64: [u8; 64] = [
        0x00, 0x00, 0x01, 0x00, 0x11, 0x01, 0x41, 0x0c, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00,
    ];

    /// evidence `V-DPSW-5/capture-02-step-1-flat-converge@L226`.
    const GET_COUNTER_ING_ALL_FRAME: [u8; 64] = [
        0x00, 0x00, 0x01, 0x00, 0x11, 0x01, 0x41, 0x0c, 0x12, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00,
    ];

    /// evidence `V-DPSW-5/capture-02-step-1-flat-converge@L266`.
    const GET_COUNTER_EGR_GOOD_FRAME: [u8; 64] = [
        0x00, 0x00, 0x01, 0x00, 0x11, 0x01, 0x41, 0x0c, 0x1b, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00,
    ];

    /// evidence `V-DPDMUX-4/capture-04-step-6-idempotent-ensure@L308`.
    const GET_COUNTER_ING_ALL_FRAME_DPDMUX: [u8; 64] = [
        0x00, 0x00, 0x01, 0x00, 0x74, 0x02, 0x41, 0x0c, 0x12, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00,
    ];

    /// evidence `V-DPSW-5/capture-02-step-1-flat-converge@L220`.
    const GET_API_VERSION: [u8; 64] = [
        0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0xc1, 0xa0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00,
    ];

    /// evidence `V-DPDMUX-4/capture-04-step-6-idempotent-ensure@L302`.
    const GET_API_VERSION_DPDMUX: [u8; 64] = [
        0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0xc1, 0xa0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00,
    ];

    /// evidence `V-DPSW-5/capture-02-step-1-flat-converge@L221`.
    const GET_API_VERSION_ANSWER: [u8; 64] = [
        0xf1, 0x00, 0x00, 0x00, 0x00, 0x00, 0xc1, 0xa0, 0x04, 0x00, 0x0a, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00,
    ];

    #[test]
    fn open_matches_the_captured_frames() {
        for captured in [OPEN_DPMAC_17, OPEN_DPMAC_10, OPEN_DPMAC_17_DPDMUX] {
            let id = u32::from_le_bytes([captured[8], captured[9], captured[10], captured[11]]);
            assert_eq!(session(id, 1, |_, _| {})[0].0, captured);
        }
    }

    #[test]
    fn close_matches_the_captured_frames() {
        for captured in [CLOSE_0111, CLOSE_0183, CLOSE_0274] {
            assert_eq!(session(1, token_of(&captured), |_, _| {})[1].0, captured);
        }
    }

    #[test]
    fn token_scoped_verbs_match_the_captured_frames() {
        for captured in [GET_ATTR_0111, GET_ATTR_0183, GET_ATTR_0274] {
            assert_eq!(sent(token_of(&captured), GetAttributes).0, captured);
        }
        for captured in [GET_MAC_ADDR_0111, GET_MAC_ADDR_0183, GET_MAC_ADDR_0274] {
            assert_eq!(sent(token_of(&captured), GetMacAddr).0, captured);
        }
        let counters = [
            (GET_COUNTER_ING_FRAME_64, DpmacCounter::IngFrame64),
            (GET_COUNTER_ING_ALL_FRAME, DpmacCounter::IngAllFrame),
            (GET_COUNTER_EGR_GOOD_FRAME, DpmacCounter::EgrGoodFrame),
            (GET_COUNTER_ING_ALL_FRAME_DPDMUX, DpmacCounter::IngAllFrame),
        ];
        for (captured, counter) in counters {
            assert_eq!(
                sent(token_of(&captured), GetCounter(counter)).0,
                captured,
                "{counter:?}"
            );
        }
    }

    #[test]
    fn api_version_matches_the_captured_frames() {
        for captured in [GET_API_VERSION, GET_API_VERSION_DPDMUX] {
            let mut recorder = Recorder {
                token: 0,
                sent: Vec::new(),
            };
            Dpmac::api_version(&mut recorder).unwrap().unwrap();
            assert_eq!(recorder.sent, [Frame(captured)]);
        }
    }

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
            Dpmac::api_version(&mut CapturedAnswer).unwrap().unwrap(),
            ApiVersion {
                major: 4,
                minor: 10
            }
        );
    }

    #[test]
    fn get_attributes_decodes_the_captured_fields() {
        let fixtures = [
            (
                "V-DPDMUX-4/capture-01-step-1-staging-dry-run@L219",
                [0x04, 0x02, 0x11, 0x00, 0xe8, 0x03, 0x00, 0x00],
                (4, 2, 17, 1_000),
            ),
            (
                "V-DPDMUX-4/capture-01-step-1-staging-dry-run@L303",
                [0x08, 0x02, 0x0a, 0x00, 0x10, 0x27, 0x00, 0x00],
                (8, 2, 10, 10_000),
            ),
            (
                "V-DPDMUX-4/capture-01-step-1-staging-dry-run@L659",
                [0x09, 0x02, 0x06, 0x00, 0xa8, 0x61, 0x00, 0x00],
                (9, 2, 6, 25_000),
            ),
        ];
        for (evidence, declared, (eth_if, link_type, id, max_rate)) in fixtures {
            assert_eq!(
                GetAttributes::decode(&answer_with(0, &declared)),
                DpmacAttributes {
                    eth_if,
                    link_type,
                    id,
                    max_rate
                },
                "{evidence}"
            );
        }
    }

    #[test]
    fn get_mac_addr_reverses_the_captured_bytes() {
        let fixtures = [
            (
                "V-DPDMUX-4/capture-01-step-1-staging-dry-run@L223",
                [0x2d, 0x96, 0x04, 0xb4, 0x63, 0xd0],
                [0xd0, 0x63, 0xb4, 0x04, 0x96, 0x2d],
            ),
            (
                "V-DPDMUX-4/capture-01-step-1-staging-dry-run@L307",
                [0x2c, 0x96, 0x04, 0xb4, 0x63, 0xd0],
                [0xd0, 0x63, 0xb4, 0x04, 0x96, 0x2c],
            ),
        ];
        for (evidence, declared, mac) in fixtures {
            assert_eq!(
                GetMacAddr::decode(&answer_with(2, &declared)),
                mac,
                "{evidence}"
            );
        }
    }

    #[test]
    fn get_counter_decodes_the_captured_value() {
        // Only counter ids 0..=27 have capture evidence; the decode does not
        // depend on the id.
        let fixtures = [
            (
                "V-DPDMUX-4/capture-02-step-2-shared-uplink-converge@L265",
                [0x08, 0x07, 0x0a, 0x00, 0x00, 0x00, 0x00, 0x00],
                657_160,
            ),
            (
                "V-DPSW-5/capture-02-step-1-flat-converge@L281",
                [0xab, 0xe0, 0x05, 0x00, 0x00, 0x00, 0x00, 0x00],
                385_195,
            ),
        ];
        for (evidence, declared, value) in fixtures {
            assert_eq!(
                GetCounter::decode(&answer_with(8, &declared)),
                value,
                "{evidence}"
            );
        }
        // No capture sets the high word; this pins the le64 read across it.
        let wide = [0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08];
        assert_eq!(
            GetCounter::decode(&answer_with(8, &wide)),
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
        // evidence `V-DPDMUX-4/capture-01-step-1-staging-dry-run@L219`.
        let declared = [0x04, 0x02, 0x11, 0x00, 0xe8, 0x03, 0x00, 0x00];
        let mut carrier = Answering(answer_with(0, &declared));
        let mut handle = Handle::<Dpmac>::open(&mut carrier, 17).unwrap().unwrap();
        let attributes = handle.send(&mut carrier, GetAttributes).unwrap().unwrap();
        assert_eq!((attributes.id, attributes.max_rate), (17, 1_000));
        handle.close(&mut carrier).unwrap().unwrap();
    }

    #[test]
    fn counter_discriminants_follow_the_c_enum_order() {
        assert_eq!(DpmacCounter::IngFrame64 as u8, 0);
        assert_eq!(DpmacCounter::IngAllFrame as u8, 18);
        assert_eq!(DpmacCounter::EgrGoodFrame as u8, 27);
        assert_eq!(DpmacCounter::EgrPfc7 as u8, 61);
        assert_eq!(DpmacCounter::from_code(61), Some(DpmacCounter::EgrPfc7));
        assert_eq!(DpmacCounter::from_code(62), None);
    }

    /// The re-render dispatcher answers all three ways on a captured frame:
    /// rendered byte-equal once the token is canonical, out of domain for a
    /// counter past the enum, and not in the family for a non-verb word. A
    /// version nibble the compiled id does not carry diverges in the header
    /// (mc-portal-backend design D15).
    #[test]
    fn rerender_answers_rendered_out_of_domain_and_not_in_family() {
        let Rerender::Rendered {
            name,
            canonical,
            rendered,
            ..
        } = rerender(&GET_COUNTER_ING_ALL_FRAME)
        else {
            panic!("a captured get_counter re-renders");
        };
        assert_eq!(name, "get_counter");
        assert_eq!(&canonical[4..6], &[0, 0]);
        assert_eq!(canonical, rendered);

        let mut v2 = GET_COUNTER_ING_ALL_FRAME;
        v2[6] = 0x42;
        let Rerender::Rendered {
            canonical,
            rendered,
            ..
        } = rerender(&v2)
        else {
            panic!("the base still matches");
        };
        assert_ne!(canonical[6], rendered[6]);

        let mut wide = GET_COUNTER_ING_ALL_FRAME;
        wide[8] = 200;
        assert_eq!(
            rerender(&wide),
            Rerender::OutOfDomain {
                subject: "dpmac",
                name: "get_counter"
            }
        );
        assert_eq!(rerender(&GET_API_VERSION), Rerender::NotInFamily);
    }
}
