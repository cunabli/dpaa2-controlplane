// Witnesses "Only family_verbs! declarations implement Verb" (mc-portal-backend design D12).

use dpaa2_hal::{Capabilities, CommandId, Dpmac, Frame, ResponseFrame, Verb};

#[derive(Clone, Copy)]
struct Forged;

impl Verb for Forged {
    type Family = Dpmac;
    type Readback = ();
    const ID: CommandId = CommandId::versioned(0x0c3, 2);
    const REQUIRES: Capabilities = Capabilities::NONE;
    const NAME: &'static str = "forged";

    fn encode_operands(&self, _frame: &mut Frame) {}

    fn decode_operands(_frame: &Frame) -> Option<Self> {
        None
    }

    fn decode(_response: &ResponseFrame) {}
}

fn main() {}
