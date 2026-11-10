// Witnesses "Commands require the matching open handle" (mc-portal-backend design D3).

use dpaa2_hal::families::dpmac::GetAttributes;
use dpaa2_hal::{Carrier, Dpmac, Frame, Handle, ResponseFrame, TransportRefusal};

struct Portal;

impl Carrier for Portal {
    fn carry(&mut self, _frame: Frame) -> Result<ResponseFrame, TransportRefusal> {
        unimplemented!()
    }
}

fn issue_after_close(mut handle: Handle<Dpmac>, carrier: &mut Portal) {
    let _ = handle.close(carrier);
    let _ = handle.send(carrier, GetAttributes);
}

fn main() {}
