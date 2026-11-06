// Witnesses "Commands require the matching open handle" (mc-portal-backend design D3).

use dpaa2_hal::{Carrier, Dpmac, Frame, Handle, ResponseFrame, TransportRefusal};

struct Portal;

impl Carrier for Portal {
    fn carry(&mut self, _frame: Frame) -> Result<ResponseFrame, TransportRefusal> {
        unimplemented!()
    }
}

fn close_twice(handle: Handle<Dpmac>, carrier: &mut Portal) {
    let _ = handle.close(carrier);
    let _ = handle.close(carrier);
}

fn main() {}
