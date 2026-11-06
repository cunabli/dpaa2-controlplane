// Witnesses "Only this crate's command sums implement FamilyCommand" (mc-portal-backend design D3).

use dpaa2_hal::{Dpmac, FamilyCommand, Frame};

struct Forged;

impl FamilyCommand for Forged {
    type Family = Dpmac;

    fn encode(self) -> Frame {
        unimplemented!()
    }
}

fn main() {}
