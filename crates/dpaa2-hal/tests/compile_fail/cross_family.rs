// Witnesses "Commands require the matching open handle" (mc-portal-backend design D3).

use dpaa2_hal::{
    Carrier, Dprc, Dpseci, FamilyCommand, Frame, Handle, ResponseFrame, TransportRefusal,
};

struct Portal;

impl Carrier for Portal {
    fn carry(&mut self, _frame: Frame) -> Result<ResponseFrame, TransportRefusal> {
        unimplemented!()
    }
}

struct DprcProbe;

impl FamilyCommand for DprcProbe {
    type Family = Dprc;

    fn encode(self) -> Frame {
        unimplemented!()
    }
}

fn issue_across(handle: &mut Handle<Dpseci>, carrier: &mut Portal) {
    let _ = handle.command(carrier, DprcProbe);
}

fn main() {}
