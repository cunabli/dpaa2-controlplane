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
use std::sync::{Mutex, PoisonError};

use crate::core::frame::{
    CommandId, Frame, HEADER_TOKEN, McStatus, ResponseFrame, STATUS_OK, Token,
};
use crate::core::portal::TransportRefusal;
use crate::core::verb::{Verb, encoded};

/// `*_CMDID_CLOSE`, the same base 0x800 v1 in every `restool/mc_v10/fsl_*_cmd.h`.
pub(crate) const COMMAND_ID_CLOSE: CommandId = CommandId::v1(0x800);

pub(crate) mod sealed {
    pub trait Sealed {}
}

/// An MC object family a [`Handle`] is opened for. Sealed: the family set is
/// this crate's closed vocabulary.
pub trait Family: sealed::Sealed {
    /// The family's OPEN command id.
    const OPEN: CommandId;

    /// The family's name as a leak audit record carries it.
    const NAME: &'static str;
}

/// A handle dropped while still open: the MC object it named may be left
/// open, and no close was sent for it (mc-portal-backend design D3).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LeakRecord {
    /// The leaked handle's family name.
    pub family: &'static str,
    /// The leaked handle's raw token.
    pub token: u16,
}

/// Crate-owned leak registry; dpaa2-mc drains it into its journal (mc-portal-backend design D10).
static LEAKED_HANDLES: Mutex<Vec<LeakRecord>> = Mutex::new(Vec::new());

/// Empty the leak registry and return every record since the last drain.
pub fn drain_leaked_handles() -> Vec<LeakRecord> {
    std::mem::take(
        &mut *LEAKED_HANDLES
            .lock()
            .unwrap_or_else(PoisonError::into_inner),
    )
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
    fn carry(&mut self, frame: Frame) -> Result<ResponseFrame, TransportRefusal>;
}

/// A token-scoped command of one family, encoded without its token: the
/// [`Handle`] stamps its own. Command frames are only mintable inside this
/// crate, so the whitelist vocabulary stays closed by construction (ADR-0021).
/// Sealed: only this crate's per-family command sums implement it.
pub trait FamilyCommand: sealed::Sealed {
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
    ) -> Result<Result<ResponseFrame, McStatus>, TransportRefusal> {
        Ok(answer(carrier.carry(stamped(command, self.token))?))
    }

    /// Send `verb` under this handle's token and decode its OK response into
    /// the verb's readback (mc-portal-backend design D12).
    ///
    /// # Errors
    ///
    /// Returns the [`TransportRefusal`] when the ioctl fails; a non-OK MC
    /// status rides back as the inner `Err`.
    pub fn send<C: Verb<Family = F>>(
        &mut self,
        carrier: &mut impl Carrier,
        verb: C,
    ) -> Result<Result<C::Readback, McStatus>, TransportRefusal> {
        let response = carrier.carry(encoded(&verb, self.token.0))?;
        Ok(answer(response).map(|frame| C::decode(&frame)))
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
            Ok(response) => {
                // The close was carried, so the session ended and no leak exists.
                std::mem::forget(self);
                Ok(answer(response).map(|_| ()))
            }
            Err(refusal) => Err((self, refusal)),
        }
    }
}

/// Records the leak and sends nothing: a destructor ioctl could not report
/// failure and would hide actuation from the journal (mc-portal-backend design D3, ADR-0003).
impl<F: Family> Drop for Handle<F> {
    fn drop(&mut self) {
        LEAKED_HANDLES
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(LeakRecord {
                family: F::NAME,
                token: self.token.0,
            });
    }
}

/// Encode `command` and stamp `token` into its header, the one token-scoped
/// frame builder.
pub(crate) fn stamped(command: impl FamilyCommand, token: Token) -> Frame {
    let mut frame = command.encode();
    frame.0[HEADER_TOKEN..HEADER_TOKEN + 2].copy_from_slice(&token.0.to_le_bytes());
    frame
}

/// Split an answered frame on its header status.
pub(crate) fn answer(frame: ResponseFrame) -> Result<ResponseFrame, McStatus> {
    match frame.status() {
        STATUS_OK => Ok(frame),
        code => Err(McStatus::from_code(code)),
    }
}

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;

    use super::*;
    use crate::core::frame::{FRAME_LEN, STATUS_READY};
    use crate::{Dprc, Dpseci};

    /// Records every sent frame and answers from a scripted queue.
    #[derive(Default)]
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

    fn opened(token: u16) -> Handle<Dpseci> {
        let mut mock = Mock::answering([Ok(ResponseFrame::new(STATUS_OK, token))]);
        Handle::<Dpseci>::open(&mut mock, 1).unwrap().unwrap()
    }

    /// A test-local dpseci command: `DPSECI_CMDID_GET_TX_QUEUE` with queue at
    /// params byte 5.
    struct GetTxQueue(u8);

    impl sealed::Sealed for GetTxQueue {}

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
        let mut mock = Mock::answering([Ok(ResponseFrame::new(STATUS_OK, 0x0777))]);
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
        let mut mock = Mock::answering([Ok(ResponseFrame::new(0x4, 0))]);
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
        let mut ok = ResponseFrame::new(STATUS_OK, 0xABCD);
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
        let mut mock = Mock::answering([Ok(ResponseFrame::new(0xA, 1))]);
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
        let mut mock = Mock::answering([Ok(ResponseFrame::new(STATUS_OK, 0x22))]);
        assert!(matches!(handle.close(&mut mock), Ok(Ok(()))));
        let sent = mock.sent[0];
        assert_eq!(sent.token(), 0x22);
        assert_eq!(sent.command_id(), CommandId::v1(0x800));
        assert!((0..FRAME_LEN - 8).all(|at| sent.param_u8(at) == 0));
    }

    #[test]
    fn close_surfaces_a_non_ok_status() {
        let handle = opened(0x22);
        let mut mock = Mock::answering([Ok(ResponseFrame::new(0xC, 0x22))]);
        assert!(matches!(
            handle.close(&mut mock),
            Ok(Err(McStatus::InvalidState))
        ));
    }

    #[test]
    fn close_gives_the_handle_back_on_a_transport_refusal() {
        let handle = opened(0x33);
        let mut mock = Mock::answering([
            Err(TransportRefusal::Busy),
            Ok(ResponseFrame::new(STATUS_OK, 0x33)),
        ]);
        let Err((handle, TransportRefusal::Busy)) = handle.close(&mut mock) else {
            panic!("expected the handle back beside the refusal");
        };
        assert_eq!(handle.token, Token(0x33));
        assert!(matches!(handle.close(&mut mock), Ok(Ok(()))));
        assert_eq!(mock.sent[1].token(), 0x33);
    }

    /// Serializes the draining tests so one drain cannot take another's record.
    static DRAINING: Mutex<()> = Mutex::new(());

    /// Drains the registry and keeps only the records carrying `token`.
    fn leaks_of(token: u16) -> Vec<LeakRecord> {
        drain_leaked_handles()
            .into_iter()
            .filter(|record| record.token == token)
            .collect()
    }

    #[test]
    fn dropping_an_open_handle_records_one_leak_and_sends_nothing() {
        let _draining = DRAINING.lock().unwrap_or_else(PoisonError::into_inner);
        let mut mock = Mock::answering([Ok(ResponseFrame::new(STATUS_OK, 0x5101))]);
        let handle = Handle::<Dprc>::open(&mut mock, 1).unwrap().unwrap();
        drop(handle);
        assert_eq!(mock.sent.len(), 1);
        assert_eq!(
            leaks_of(0x5101),
            [LeakRecord {
                family: "dprc",
                token: 0x5101
            }]
        );
    }

    #[test]
    fn closing_with_either_verdict_records_no_leak() {
        let _draining = DRAINING.lock().unwrap_or_else(PoisonError::into_inner);
        let mut mock = Mock::answering([
            Ok(ResponseFrame::new(STATUS_OK, 0x5201)),
            Ok(ResponseFrame::new(0xC, 0x5202)),
        ]);
        assert!(matches!(opened(0x5201).close(&mut mock), Ok(Ok(()))));
        assert!(matches!(
            opened(0x5202).close(&mut mock),
            Ok(Err(McStatus::InvalidState))
        ));
        assert_eq!(leaks_of(0x5201), []);
        assert_eq!(leaks_of(0x5202), []);
    }

    #[test]
    fn a_handle_returned_by_a_refused_close_records_only_when_dropped() {
        let _draining = DRAINING.lock().unwrap_or_else(PoisonError::into_inner);
        let mut mock = Mock::answering([Err(TransportRefusal::Busy)]);
        let Err((handle, TransportRefusal::Busy)) = opened(0x5301).close(&mut mock) else {
            panic!("expected the handle back beside the refusal");
        };
        assert_eq!(leaks_of(0x5301), []);
        drop(handle);
        assert_eq!(mock.sent.len(), 1);
        assert_eq!(
            leaks_of(0x5301),
            [LeakRecord {
                family: "dpseci",
                token: 0x5301
            }]
        );
    }
}
