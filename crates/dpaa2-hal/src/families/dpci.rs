//! The dpci family: its handle marker, its token-scoped verbs, and its token-0
//! API-version query (mc-portal-backend design D1, D3, D12;
//! tier-c-families design D8). Ids and operand layouts mirror
//! `restool/mc_v10/fsl_dpci_cmd.h`; create and destroy ride the dprc token,
//! so they live in [`crate::families::dprc`].

use crate::core::frame::{CommandId, Frame, McStatus};
use crate::core::handle::{Carrier, Family, answer, sealed};
use crate::core::portal::{ApiVersion, TransportRefusal};
use crate::core::verb::{Capabilities, family_verbs};

/// The dpci family marker.
#[derive(Debug)]
pub enum Dpci {}

impl sealed::Sealed for Dpci {}

impl Family for Dpci {
    /// `DPCI_CMDID_OPEN` (`restool/mc_v10/fsl_dpci_cmd.h`).
    const OPEN: CommandId = CommandId::v1(0x807);
    const NAME: &'static str = "dpci";
}

/// `DPCI_CMDID_GET_API_VERSION` (`restool/mc_v10/fsl_dpci_cmd.h`).
const COMMAND_ID_GET_API_VERSION: CommandId = CommandId::v1(0xa07);

impl Dpci {
    /// Send `GET_API_VERSION` (token 0, no params, as
    /// `dpci_get_api_version_v10` in `restool/mc_v10/dpci.c` sends it) and
    /// decode `struct dpci_rsp_get_api_version`: le16 major at params byte 0,
    /// minor at 2.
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

/// `struct dpci_rsp_get_attr` (`restool/mc_v10/fsl_dpci_cmd.h`), as
/// `dpci_get_attributes_v10` reads it (`restool/mc_v10/dpci.c`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DpciAttributes {
    /// The object id, le32 at params byte 0.
    pub id: u32,
    /// Receive priorities, params byte 6.
    pub num_of_priorities: u8,
}

/// `struct dpci_rsp_get_peer_attr` (`restool/mc_v10/fsl_dpci_cmd.h`), as
/// `dpci_get_peer_attributes_v10` reads it (`restool/mc_v10/dpci.c`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DpciPeerAttributes {
    /// The peer object id, le32 at params byte 0.
    pub peer_id: u32,
    /// The peer's receive priorities, params byte 8.
    pub num_of_priorities: u8,
}

// The catalogued token-scoped dpci verbs (descriptor IR catalogue, dpci;
// ADR-0026). Readbacks decode what restool's client reads.
family_verbs! {
    family Dpci;

    /// `DPCI_CMDID_GET_ATTR`, no operands; reads back `struct dpci_rsp_get_attr`.
    GetAttributes as "get_attr" = CommandId::v1(0x004), Capabilities::NONE => DpciAttributes {
        encode |_, _frame| {}
        decode_operands |_frame| { Some(Self) }
        decode |response| {
            DpciAttributes {
                id: response.param_u32(0),
                num_of_priorities: response.param_u8(6),
            }
        }
    }

    /// `DPCI_CMDID_GET_LINK_STATE`, no operands; reads back whether the link
    /// is up: `struct dpci_rsp_get_link_state` byte 0, `DPCI_UP_SHIFT` 0,
    /// size 1.
    GetLinkState as "get_link_state" = CommandId::v1(0x0e1), Capabilities::NONE => bool {
        encode |_, _frame| {}
        decode_operands |_frame| { Some(Self) }
        decode |response| { response.param_u8(0) & 0x1 != 0 }
    }

    /// `DPCI_CMDID_GET_PEER_ATTR`, no operands; reads back `struct
    /// dpci_rsp_get_peer_attr`.
    GetPeerAttributes as "get_peer_attr" = CommandId::v1(0x0e2), Capabilities::NONE => DpciPeerAttributes {
        encode |_, _frame| {}
        decode_operands |_frame| { Some(Self) }
        decode |response| {
            DpciPeerAttributes {
                peer_id: response.param_u32(0),
                num_of_priorities: response.param_u8(8),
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

    /// Open dpci 1 under token 7, run `send` on the handle, close, and return
    /// every frame the handle sent.
    fn session(send: impl FnOnce(&mut Handle<Dpci>, &mut Recorder)) -> Vec<Frame> {
        let mut recorder = Recorder {
            token: 7,
            sent: Vec::new(),
        };
        let mut handle = Handle::<Dpci>::open(&mut recorder, 1).unwrap().unwrap();
        send(&mut handle, &mut recorder);
        handle.close(&mut recorder).unwrap().unwrap();
        recorder.sent
    }

    /// The frame `verb` sends inside a dpci session, checked against its
    /// operand decode.
    fn sent<C: Verb<Family = Dpci> + core::fmt::Debug + PartialEq>(verb: C) -> Frame {
        let frame = session(|handle, recorder| {
            handle.send(recorder, verb).unwrap().unwrap();
        })[1];
        assert_eq!(C::decode_operands(&frame), Some(verb));
        frame
    }

    #[test]
    fn the_session_carries_the_catalogued_open_and_close_words() {
        let frames = session(|_, _| {});
        assert_eq!(frames[0].command_id().raw(), 0x8071);
        assert_eq!(frames[0].param_u32(0), 1);
        assert_eq!(frames[1].command_id().raw(), 0x8001);
        assert_eq!(frames[1].token(), 7);
    }

    #[test]
    fn token_scoped_verbs_carry_the_catalogued_words() {
        assert_eq!(sent(GetAttributes).command_id().raw(), 0x0041);
        assert_eq!(sent(GetLinkState).command_id().raw(), 0x0e11);
        assert_eq!(sent(GetPeerAttributes).command_id().raw(), 0x0e21);
    }

    #[test]
    fn api_version_sends_the_catalogued_word_under_token_0() {
        let mut recorder = Recorder {
            token: 0,
            sent: Vec::new(),
        };
        Dpci::api_version(&mut recorder).unwrap().unwrap();
        assert_eq!(recorder.sent.len(), 1);
        assert_eq!(recorder.sent[0].command_id().raw(), 0xa071);
        assert_eq!(recorder.sent[0].token(), 0);
    }

    #[test]
    fn reads_decode_the_declared_fields() {
        assert_eq!(
            GetAttributes::decode(&answer_with(0, &[0x02, 0, 0, 0, 0, 0, 0x04])),
            DpciAttributes {
                id: 2,
                num_of_priorities: 4
            }
        );
        assert_eq!(
            GetPeerAttributes::decode(&answer_with(0, &[0x03, 0, 0, 0, 0, 0, 0, 0, 0x02])),
            DpciPeerAttributes {
                peer_id: 3,
                num_of_priorities: 2
            }
        );
        // Bits above the `up` field are the 0xa5 echo stand-in; only bit 0 counts.
        assert!(GetLinkState::decode(&answer_with(0, &[0xa5])));
        assert!(!GetLinkState::decode(&answer_with(0, &[0xa4])));
    }
}
