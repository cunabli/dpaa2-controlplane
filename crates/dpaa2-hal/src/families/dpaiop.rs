//! The dpaiop family: its handle marker, its token-scoped verbs, and its
//! token-0 API-version query (mc-portal-backend design D1, D3, D12;
//! tier-c-families design D8). Ids and operand layouts mirror
//! `restool/mc_v10/fsl_dpaiop_cmd.h`; create and destroy ride the dprc token,
//! so they live in [`crate::families::dprc`].

use crate::core::frame::{CommandId, Frame, McStatus};
use crate::core::handle::{Carrier, Family, answer, sealed};
use crate::core::portal::{ApiVersion, TransportRefusal};
use crate::core::verb::{Capabilities, family_verbs};

/// The dpaiop family marker.
#[derive(Debug)]
pub enum Dpaiop {}

impl sealed::Sealed for Dpaiop {}

impl Family for Dpaiop {
    /// `DPAIOP_CMDID_OPEN` (`restool/mc_v10/fsl_dpaiop_cmd.h`).
    const OPEN: CommandId = CommandId::v1(0x80a);
    const NAME: &'static str = "dpaiop";
}

/// `DPAIOP_CMDID_GET_API_VERSION` (`restool/mc_v10/fsl_dpaiop_cmd.h`).
const COMMAND_ID_GET_API_VERSION: CommandId = CommandId::v1(0xa0a);

impl Dpaiop {
    /// Send `GET_API_VERSION` (token 0, no params, as
    /// `dpaiop_get_api_version_v10` in `restool/mc_v10/dpaiop.c` sends it) and
    /// decode `struct dpaiop_rsp_get_api_version`: le16 major at params byte
    /// 0, minor at 2.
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

/// `struct dpaiop_rsp_get_attributes` (`restool/mc_v10/fsl_dpaiop_cmd.h`), as
/// `dpaiop_get_attributes_v10` reads it (`restool/mc_v10/dpaiop.c`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DpaiopAttributes {
    /// The object id, le32 at params byte 0.
    pub id: u32,
}

/// `struct dpaiop_rsp_get_sl_version` (`restool/mc_v10/fsl_dpaiop_cmd.h`), as
/// `dpaiop_get_sl_version_v10` reads it (`restool/mc_v10/dpaiop.c`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DpaiopSlVersion {
    /// The service-layer major version, le32 at params byte 0.
    pub major: u32,
    /// The service-layer minor version, le32 at params byte 4.
    pub minor: u32,
    /// The service-layer revision, le32 at params byte 8.
    pub revision: u32,
}

// The catalogued token-scoped dpaiop verbs (descriptor IR catalogue, dpaiop;
// ADR-0026). Readbacks decode what restool's client reads.
family_verbs! {
    family Dpaiop;

    /// `DPAIOP_CMDID_GET_ATTR`, no operands; reads back `struct
    /// dpaiop_rsp_get_attributes`.
    GetAttributes as "get_attr" = CommandId::v1(0x004), Capabilities::NONE => DpaiopAttributes {
        encode |_, _frame| {}
        decode_operands |_frame| { Some(Self) }
        decode |response| { DpaiopAttributes { id: response.param_u32(0) } }
    }

    /// `DPAIOP_CMDID_GET_SL_VERSION`, no operands; reads back `struct
    /// dpaiop_rsp_get_sl_version`.
    GetSlVersion as "get_sl_version" = CommandId::v1(0x282), Capabilities::NONE => DpaiopSlVersion {
        encode |_, _frame| {}
        decode_operands |_frame| { Some(Self) }
        decode |response| {
            DpaiopSlVersion {
                major: response.param_u32(0),
                minor: response.param_u32(4),
                revision: response.param_u32(8),
            }
        }
    }

    /// `DPAIOP_CMDID_GET_STATE`, no operands; reads back the raw
    /// `DPAIOP_STATE_*` mask, le32 at params byte 0 (`struct
    /// dpaiop_rsp_get_state`).
    GetState as "get_state" = CommandId::v1(0x283), Capabilities::NONE => u32 {
        encode |_, _frame| {}
        decode_operands |_frame| { Some(Self) }
        decode |response| { response.param_u32(0) }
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

    /// Open dpaiop 1 under token 7, run `send` on the handle, close, and
    /// return every frame the handle sent.
    fn session(send: impl FnOnce(&mut Handle<Dpaiop>, &mut Recorder)) -> Vec<Frame> {
        let mut recorder = Recorder {
            token: 7,
            sent: Vec::new(),
        };
        let mut handle = Handle::<Dpaiop>::open(&mut recorder, 1).unwrap().unwrap();
        send(&mut handle, &mut recorder);
        handle.close(&mut recorder).unwrap().unwrap();
        recorder.sent
    }

    /// The frame `verb` sends inside a dpaiop session, checked against its
    /// operand decode.
    fn sent<C: Verb<Family = Dpaiop> + core::fmt::Debug + PartialEq>(verb: C) -> Frame {
        let frame = session(|handle, recorder| {
            handle.send(recorder, verb).unwrap().unwrap();
        })[1];
        assert_eq!(C::decode_operands(&frame), Some(verb));
        frame
    }

    #[test]
    fn the_session_carries_the_catalogued_open_and_close_words() {
        let frames = session(|_, _| {});
        assert_eq!(frames[0].command_id().raw(), 0x80a1);
        assert_eq!(frames[0].param_u32(0), 1);
        assert_eq!(frames[1].command_id().raw(), 0x8001);
        assert_eq!(frames[1].token(), 7);
    }

    #[test]
    fn token_scoped_verbs_carry_the_catalogued_words() {
        assert_eq!(sent(GetAttributes).command_id().raw(), 0x0041);
        assert_eq!(sent(GetSlVersion).command_id().raw(), 0x2821);
        assert_eq!(sent(GetState).command_id().raw(), 0x2831);
    }

    #[test]
    fn api_version_sends_the_catalogued_word_under_token_0() {
        let mut recorder = Recorder {
            token: 0,
            sent: Vec::new(),
        };
        Dpaiop::api_version(&mut recorder).unwrap().unwrap();
        assert_eq!(recorder.sent.len(), 1);
        assert_eq!(recorder.sent[0].command_id().raw(), 0xa0a1);
        assert_eq!(recorder.sent[0].token(), 0);
    }

    #[test]
    fn reads_decode_the_declared_fields() {
        assert_eq!(
            GetAttributes::decode(&answer_with(0, &[0x03, 0, 0, 0])),
            DpaiopAttributes { id: 3 }
        );
        assert_eq!(
            GetSlVersion::decode(&answer_with(0, &[1, 0, 0, 0, 2, 0, 0, 0, 3, 0, 0, 0])),
            DpaiopSlVersion {
                major: 1,
                minor: 2,
                revision: 3
            }
        );
        assert_eq!(GetState::decode(&answer_with(0, &[0x40, 0, 0, 0])), 0x40);
    }
}
