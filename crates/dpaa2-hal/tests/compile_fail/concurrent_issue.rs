// Witnesses "Concurrent issue does not compile" (mc-portal-backend design D3).

use dpaa2_hal::families::dpmac::GetAttributes;
use dpaa2_hal::{Carrier, Dpmac, Frame, Handle, ResponseFrame, TransportRefusal};

struct Portal;

impl Carrier for Portal {
    fn carry(&mut self, _frame: Frame) -> Result<ResponseFrame, TransportRefusal> {
        unimplemented!()
    }
}

fn issue_concurrently(handle: &mut Handle<Dpmac>, first: &mut Portal, second: &mut Portal) {
    std::thread::scope(|scope| {
        scope.spawn(|| handle.send(first, GetAttributes));
        scope.spawn(|| handle.send(second, GetAttributes));
    });
}

fn main() {}
