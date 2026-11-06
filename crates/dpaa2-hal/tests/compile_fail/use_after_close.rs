// Witnesses "Commands require the matching open handle" (mc-portal-backend design D3).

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

fn issue_after_close(mut handle: Handle<Dpseci>, carrier: &mut Portal) {
    let _ = handle.close(carrier);
    let _ = handle.command(carrier, Probe);
}

fn main() {}
