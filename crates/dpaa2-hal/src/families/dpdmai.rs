//! The dpdmai family: its handle marker, its token-scoped verb, and its
//! token-0 API-version query (mc-portal-backend design D1, D3, D12;
//! tier-c-families design D8). Ids and operand layouts mirror
//! `restool/mc_v10/fsl_dpdmai_cmd.h`; create and destroy ride the dprc token,
//! so they live in [`crate::families::dprc`].

use crate::core::frame::{CommandId, Frame, McStatus};
use crate::core::handle::{Carrier, Family, answer, sealed};
use crate::core::portal::{ApiVersion, TransportRefusal};
use crate::core::verb::{Capabilities, family_verbs};

/// The dpdmai family marker.
#[derive(Debug)]
pub enum Dpdmai {}

impl sealed::Sealed for Dpdmai {}

impl Family for Dpdmai {
    /// `DPDMAI_CMDID_OPEN` (`restool/mc_v10/fsl_dpdmai_cmd.h`).
    const OPEN: CommandId = CommandId::v1(0x80e);
    const NAME: &'static str = "dpdmai";
}

/// `DPDMAI_CMDID_GET_API_VERSION` (`restool/mc_v10/fsl_dpdmai_cmd.h`).
const COMMAND_ID_GET_API_VERSION: CommandId = CommandId::v1(0xa0e);

impl Dpdmai {
    /// Send `GET_API_VERSION` (token 0, no params, as
    /// `dpdmai_get_api_version_v10` in `restool/mc_v10/dpdmai.c` sends it) and
    /// decode `struct dpdmai_rsp_get_api_version`: le16 major at params byte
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

/// `struct dpdmai_rsp_get_attr` (`restool/mc_v10/fsl_dpdmai_cmd.h`), as
/// `dpdmai_get_attributes_v10` reads it (`restool/mc_v10/dpdmai.c`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DpdmaiAttributes {
    /// The object id, le32 at params byte 0.
    pub id: u32,
    /// Priorities, params byte 4.
    pub num_of_priorities: u8,
    /// Queues, params byte 5.
    pub num_of_queues: u8,
    /// The raw `DPDMAI_OPT_*` mask (`restool/mc_v10/fsl_dpdmai.h`), le32 at
    /// params byte 8.
    pub options: u32,
}

// The catalogued token-scoped dpdmai verb (descriptor IR catalogue, dpdmai;
// ADR-0026). The readback decodes what restool's client reads.
family_verbs! {
    family Dpdmai;

    /// `DPDMAI_CMDID_GET_ATTR`, a `DPDMAI_CMD_V3` id, no operands; reads back
    /// `struct dpdmai_rsp_get_attr`.
    GetAttributes as "get_attr" = CommandId::versioned(0x004, 3), Capabilities::NONE => DpdmaiAttributes {
        encode |_, _frame| {}
        decode_operands |_frame| { Some(Self) }
        decode |response| {
            DpdmaiAttributes {
                id: response.param_u32(0),
                num_of_priorities: response.param_u8(4),
                num_of_queues: response.param_u8(5),
                options: response.param_u32(8),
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

    /// Open dpdmai 1 under token 7, run `send` on the handle, close, and
    /// return every frame the handle sent.
    fn session(send: impl FnOnce(&mut Handle<Dpdmai>, &mut Recorder)) -> Vec<Frame> {
        let mut recorder = Recorder {
            token: 7,
            sent: Vec::new(),
        };
        let mut handle = Handle::<Dpdmai>::open(&mut recorder, 1).unwrap().unwrap();
        send(&mut handle, &mut recorder);
        handle.close(&mut recorder).unwrap().unwrap();
        recorder.sent
    }

    #[test]
    fn the_session_carries_the_catalogued_open_and_close_words() {
        let frames = session(|_, _| {});
        assert_eq!(frames[0].command_id().raw(), 0x80e1);
        assert_eq!(frames[0].param_u32(0), 1);
        assert_eq!(frames[1].command_id().raw(), 0x8001);
        assert_eq!(frames[1].token(), 7);
    }

    #[test]
    fn get_attr_carries_the_catalogued_v3_word() {
        let frame = session(|handle, recorder| {
            handle.send(recorder, GetAttributes).unwrap().unwrap();
        })[1];
        assert_eq!(frame.command_id().raw(), 0x0043);
        assert_eq!(GetAttributes::decode_operands(&frame), Some(GetAttributes));
    }

    #[test]
    fn api_version_sends_the_catalogued_word_under_token_0() {
        let mut recorder = Recorder {
            token: 0,
            sent: Vec::new(),
        };
        Dpdmai::api_version(&mut recorder).unwrap().unwrap();
        assert_eq!(recorder.sent.len(), 1);
        assert_eq!(recorder.sent[0].command_id().raw(), 0xa0e1);
        assert_eq!(recorder.sent[0].token(), 0);
    }

    #[test]
    fn get_attr_decodes_the_declared_fields() {
        assert_eq!(
            GetAttributes::decode(&answer_with(
                0,
                &[
                    0x02, 0, 0, 0, 0x02, 0x01, 0xa5, 0xa5, 0x01, 0x02, 0x03, 0x04
                ]
            )),
            DpdmaiAttributes {
                id: 2,
                num_of_priorities: 2,
                num_of_queues: 1,
                options: 0x0403_0201
            }
        );
    }
}
