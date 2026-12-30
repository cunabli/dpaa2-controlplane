//! `dpaa2ctl object dpaiop`: the AIOP containers of the board (nested-cli task 5.1).

use dpaa2_api::contract::McControl;
use dpaa2_api::core::family::Family;

use super::super::read_back::ObjectPresence;
use super::super::verbs::{List, ListArguments, ObjectList, ReadBack};
use crate::error::report::Failure;

/// The family this module reads.
pub(crate) const FAMILY: Family = Family::Dpaiop;

/// The verbs of the family.
pub(crate) struct Objects;

impl List for Objects {
    type Arguments = ListArguments;
    type Report = ObjectList;

    fn list<M: McControl>(mc: &M, arguments: &ListArguments) -> Result<ObjectList, Failure> {
        Ok(ObjectList::read(mc, FAMILY, arguments)?)
    }
}

// A family without a read is answered with whether its list holds the object.
impl ReadBack for Objects {
    const FAMILY: Family = FAMILY;
    type Report = ObjectPresence;
}
