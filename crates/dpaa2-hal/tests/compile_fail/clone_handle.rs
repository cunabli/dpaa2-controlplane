// Witnesses "Concurrent issue does not compile" (mc-portal-backend design D3).

use dpaa2_hal::{Carrier, Dpmac, Frame, Handle, ResponseFrame, TransportRefusal};

struct Portal;

impl Carrier for Portal {
    fn carry(&mut self, _frame: Frame) -> Result<ResponseFrame, TransportRefusal> {
        unimplemented!()
    }
}

fn duplicate(handle: Handle<Dpmac>) {
    let _ = handle.clone();
}

fn main() {}
