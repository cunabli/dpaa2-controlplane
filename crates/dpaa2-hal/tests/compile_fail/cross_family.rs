// Witnesses "Commands require the matching open handle" (mc-portal-backend design D3).

use dpaa2_hal::{Carrier, Dprc, DpseciCommand, Frame, Handle, ResponseFrame, TransportRefusal};

struct Portal;

impl Carrier for Portal {
    fn carry(&mut self, _frame: Frame) -> Result<ResponseFrame, TransportRefusal> {
        unimplemented!()
    }
}

fn issue_across(handle: &mut Handle<Dprc>, carrier: &mut Portal) {
    let _ = handle.command(carrier, DpseciCommand::GetAttributes);
}

fn main() {}
