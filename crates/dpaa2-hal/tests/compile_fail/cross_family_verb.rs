// Witnesses "A verb requires its family's open handle" (mc-portal-backend design D12).
// It carries the cross-family witness alone since the value-level `cross_family` retired.

use dpaa2_hal::families::dpmac::GetAttributes;
use dpaa2_hal::{Carrier, Dprc, Frame, Handle, ResponseFrame, TransportRefusal};

struct Portal;

impl Carrier for Portal {
    fn carry(&mut self, _frame: Frame) -> Result<ResponseFrame, TransportRefusal> {
        unimplemented!()
    }
}

fn send_across(handle: &mut Handle<Dprc>, carrier: &mut Portal) {
    let _ = handle.send(carrier, GetAttributes);
}

fn main() {}
