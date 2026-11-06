//! Family-marked open-witness handles over an MC portal
//! (mc-portal-backend design D3).
//!
//! A [`Handle`] exists only between a successful MC OPEN and its consuming
//! [`Handle::close`], so use-after-close and double-close are move errors. The
//! family marker lives only in the type: the token stays a bare u16 on the
//! wire, and a command typed to another family does not compile. Every command
//! takes `&mut` on both the handle and the [`Carrier`], so two in-flight
//! commands on one portal are unrepresentable. Policy stays out (ADR-0018):
//! each call types its outcome and judges none.

use std::marker::PhantomData;

use crate::frame::{CommandId, Frame, HEADER_TOKEN, McStatus, STATUS_OK, Token};
use crate::portal::TransportRefusal;

/// `*_CMDID_CLOSE`, the same base 0x800 v1 in every `restool/mc_v10/fsl_*_cmd.h`.
const COMMAND_ID_CLOSE: CommandId = CommandId::v1(0x800);

mod sealed {
    pub trait Sealed {}
}

/// An MC object family a [`Handle`] is opened for. Sealed: the family set is
/// this crate's closed vocabulary.
pub trait Family: sealed::Sealed {
    /// The family's OPEN command id.
    const OPEN: CommandId;
}

/// The dpseci family marker.
#[derive(Debug)]
pub enum Dpseci {}

impl sealed::Sealed for Dpseci {}

impl Family for Dpseci {
    /// `DPSECI_CMDID_OPEN` (`restool/mc_v10/fsl_dpseci_cmd.h`).
    const OPEN: CommandId = CommandId::v1(0x809);
}

/// The dprc family marker.
#[derive(Debug)]
pub enum Dprc {}

impl sealed::Sealed for Dprc {}

impl Family for Dprc {
    /// `DPRC_CMDID_OPEN` (`restool/mc_v10/fsl_dprc_cmd.h`).
    const OPEN: CommandId = CommandId::v1(0x805);
}

/// The transport seam a [`Handle`] drives: one frame out, its answer back.
/// `&mut self` gives the caller exclusive use of the portal for the round
/// trip.
pub trait Carrier {
    /// Carry `frame` to the MC and return the answered frame.
    ///
    /// # Errors
    ///
    /// Returns the [`TransportRefusal`] when the command never got an answer.
    fn carry(&mut self, frame: Frame) -> Result<Frame, TransportRefusal>;
}

/// A token-scoped command of one family, encoded without its token: the
/// [`Handle`] stamps its own. Command frames are only mintable inside this
/// crate, so the whitelist vocabulary stays closed by construction (ADR-0021).
pub trait FamilyCommand {
    /// The family whose open handle carries this command.
    type Family: Family;

    /// Encode the command id and params; the header token is overwritten.
    fn encode(self) -> Frame;
}

/// An open MC object session of family `F`. Neither `Clone` nor `Copy`; only
/// [`Handle::close`] ends it.
#[derive(Debug)]
pub struct Handle<F: Family> {
    token: Token,
    family: PhantomData<F>,
}

impl<F: Family> Handle<F> {
    /// Open object `id` of family `F`; the token comes from the response header.
    /// The id sits at params byte 0, the `struct dpseci_cmd_open` layout every
    /// family shares (`restool/mc_v10/fsl_dpseci_cmd.h`).
    ///
    /// # Errors
    ///
    /// Returns the [`TransportRefusal`] when the ioctl fails; a non-OK MC
    /// status rides back as the inner `Err`, with no handle.
    pub fn open(
        carrier: &mut impl Carrier,
        id: u32,
    ) -> Result<Result<Self, McStatus>, TransportRefusal> {
        let mut frame = Frame::command(F::OPEN, 0);
        frame.set_param_u32(0, id);
        Ok(answer(carrier.carry(frame)?).map(|response| Self {
            token: Token(response.token()),
            family: PhantomData,
        }))
    }

    /// Send `command` under this handle's token and return the OK response
    /// frame for the caller to decode.
    ///
    /// # Errors
    ///
    /// Returns the [`TransportRefusal`] when the ioctl fails; a non-OK MC
    /// status rides back as the inner `Err`.
    pub fn command(
        &mut self,
        carrier: &mut impl Carrier,
        command: impl FamilyCommand<Family = F>,
    ) -> Result<Result<Frame, McStatus>, TransportRefusal> {
        let mut frame = command.encode();
        frame.0[HEADER_TOKEN..HEADER_TOKEN + 2].copy_from_slice(&self.token.0.to_le_bytes());
        Ok(answer(carrier.carry(frame)?))
    }

    /// Close the session, consuming the handle, and return the MC's verdict.
    ///
    /// # Errors
    ///
    /// On a transport refusal the object may still be open at the MC, so the
    /// handle comes back beside the [`TransportRefusal`] for policy above to
    /// retry.
    pub fn close(
        self,
        carrier: &mut impl Carrier,
    ) -> Result<Result<(), McStatus>, (Self, TransportRefusal)> {
        match carrier.carry(Frame::command(COMMAND_ID_CLOSE, self.token.0)) {
            Ok(response) => Ok(answer(response).map(|_| ())),
            Err(refusal) => Err((self, refusal)),
        }
    }
}

/// Split an answered frame on its header status.
fn answer(frame: Frame) -> Result<Frame, McStatus> {
    match frame.status() {
        STATUS_OK => Ok(frame),
        code => Err(McStatus::from_code(code)),
    }
}

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;

    use super::*;
    use crate::frame::{FRAME_LEN, HEADER_STATUS, STATUS_READY};

    /// Records every sent frame and answers from a scripted queue.
    #[derive(Default)]
    struct Mock {
        sent: Vec<Frame>,
        answers: VecDeque<Result<Frame, TransportRefusal>>,
    }

    impl Mock {
        fn answering(answers: impl IntoIterator<Item = Result<Frame, TransportRefusal>>) -> Self {
            Self {
                sent: Vec::new(),
                answers: answers.into_iter().collect(),
            }
        }
    }

    impl Carrier for Mock {
        fn carry(&mut self, frame: Frame) -> Result<Frame, TransportRefusal> {
            self.sent.push(frame);
            self.answers.pop_front().expect("a scripted answer")
        }
    }

    fn response(status: u8, token: u16) -> Frame {
        let mut bytes = [0u8; FRAME_LEN];
        bytes[HEADER_STATUS] = status;
        bytes[HEADER_TOKEN..HEADER_TOKEN + 2].copy_from_slice(&token.to_le_bytes());
        Frame(bytes)
    }

    fn opened(token: u16) -> Handle<Dpseci> {
        let mut mock = Mock::answering([Ok(response(STATUS_OK, token))]);
        Handle::<Dpseci>::open(&mut mock, 1).unwrap().unwrap()
    }

    /// A test-local dpseci command: `DPSECI_CMDID_GET_TX_QUEUE` with queue at
    /// params byte 5.
    struct GetTxQueue(u8);

    impl FamilyCommand for GetTxQueue {
        type Family = Dpseci;

        fn encode(self) -> Frame {
            let mut frame = Frame::command(CommandId::v1(0x197), 0);
            frame.set_param_u8(5, self.0);
            frame
        }
    }

    #[test]
    fn open_sends_the_family_open_and_mints_the_response_token() {
        let mut mock = Mock::answering([Ok(response(STATUS_OK, 0x0777))]);
        let handle = Handle::<Dpseci>::open(&mut mock, 0x0102_0304)
            .unwrap()
            .unwrap();
        assert_eq!(handle.token, Token(0x0777));
        let sent = mock.sent[0];
        assert_eq!(sent.status(), STATUS_READY);
        assert_eq!(sent.token(), 0);
        assert_eq!(sent.command_id(), CommandId::v1(0x809));
        assert_eq!(sent.param_u32(0), 0x0102_0304);
    }

    #[test]
    fn open_surfaces_a_non_ok_status_without_a_handle() {
        let mut mock = Mock::answering([Ok(response(0x4, 0))]);
        let refused = Handle::<Dpseci>::open(&mut mock, 1).unwrap();
        assert!(matches!(refused, Err(McStatus::NoPrivilege)));
    }

    #[test]
    fn open_surfaces_the_transport_refusal() {
        let mut mock = Mock::answering([Err(TransportRefusal::WhitelistDenied)]);
        assert!(matches!(
            Handle::<Dpseci>::open(&mut mock, 1),
            Err(TransportRefusal::WhitelistDenied)
        ));
    }

    #[test]
    fn command_stamps_the_handle_token_and_returns_the_ok_frame() {
        let mut handle = opened(0xABCD);
        let mut ok = response(STATUS_OK, 0xABCD);
        ok.set_param_u32(4, 0xdead_beef);
        let mut mock = Mock::answering([Ok(ok)]);
        let answered = handle.command(&mut mock, GetTxQueue(7)).unwrap().unwrap();
        assert_eq!(answered, ok);
        let sent = mock.sent[0];
        assert_eq!(sent.token(), 0xABCD);
        assert_eq!(sent.command_id(), CommandId::v1(0x197));
        assert_eq!(sent.param_u8(5), 7);
    }

    #[test]
    fn command_surfaces_a_non_ok_status() {
        let mut handle = opened(1);
        let mut mock = Mock::answering([Ok(response(0xA, 1))]);
        assert!(matches!(
            handle.command(&mut mock, GetTxQueue(0)),
            Ok(Err(McStatus::Busy))
        ));
    }

    #[test]
    fn command_surfaces_the_transport_refusal() {
        let mut handle = opened(1);
        let mut mock = Mock::answering([Err(TransportRefusal::TimedOut)]);
        assert!(matches!(
            handle.command(&mut mock, GetTxQueue(0)),
            Err(TransportRefusal::TimedOut)
        ));
    }

    #[test]
    fn close_consumes_the_handle_and_returns_the_ok_verdict() {
        let handle = opened(0x22);
        let mut mock = Mock::answering([Ok(response(STATUS_OK, 0x22))]);
        assert!(matches!(handle.close(&mut mock), Ok(Ok(()))));
        let sent = mock.sent[0];
        assert_eq!(sent.token(), 0x22);
        assert_eq!(sent.command_id(), CommandId::v1(0x800));
        assert!((0..FRAME_LEN - 8).all(|at| sent.param_u8(at) == 0));
    }

    #[test]
    fn close_surfaces_a_non_ok_status() {
        let handle = opened(0x22);
        let mut mock = Mock::answering([Ok(response(0xC, 0x22))]);
        assert!(matches!(
            handle.close(&mut mock),
            Ok(Err(McStatus::InvalidState))
        ));
    }

    #[test]
    fn close_gives_the_handle_back_on_a_transport_refusal() {
        let handle = opened(0x33);
        let mut mock =
            Mock::answering([Err(TransportRefusal::Busy), Ok(response(STATUS_OK, 0x33))]);
        let Err((handle, TransportRefusal::Busy)) = handle.close(&mut mock) else {
            panic!("expected the handle back beside the refusal");
        };
        assert_eq!(handle.token, Token(0x33));
        assert!(matches!(handle.close(&mut mock), Ok(Ok(()))));
        assert_eq!(mock.sent[1].token(), 0x33);
    }
}
