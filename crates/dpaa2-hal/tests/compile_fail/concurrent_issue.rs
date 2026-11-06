// Witnesses "Concurrent issue does not compile" (mc-portal-backend design D3).

use dpaa2_hal::{Carrier, Dpseci, FamilyCommand, Frame, Handle, ResponseFrame, TransportRefusal};

struct Portal;

impl Carrier for Portal {
    fn carry(&mut self, _frame: Frame) -> Result<ResponseFrame, TransportRefusal> {
        unimplemented!()
    }
}

struct Probe;

impl FamilyCommand for Probe {
    type Family = Dpseci;

    fn encode(self) -> Frame {
        unimplemented!()
    }
}

fn issue_concurrently(handle: &mut Handle<Dpseci>, first: &mut Portal, second: &mut Portal) {
    std::thread::scope(|scope| {
        scope.spawn(|| handle.command(first, Probe));
        scope.spawn(|| handle.command(second, Probe));
    });
}

fn main() {}
