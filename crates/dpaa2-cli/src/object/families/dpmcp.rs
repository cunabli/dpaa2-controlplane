//! `dpaa2ctl object dpmcp`: the command portals of the board (nested-cli task 5.1;
//! nested-cli task 5.4).

use std::path::Path;

use dpaa2_api::contract::{KernelControl, McControl};
use dpaa2_api::core::family::Family;

use super::super::identity::{self, Identity};
use super::super::verbs::{List, ListArguments, ObjectList, PoolObject, Show};
use crate::error::report::Failure;

/// The family this module reads.
pub(crate) const FAMILY: Family = Family::Dpmcp;

/// The verbs of the family.
pub(crate) struct Objects;

impl List for Objects {
    type Arguments = ListArguments;
    type Report = ObjectList;

    fn list<M: McControl>(mc: &M, arguments: &ListArguments) -> Result<ObjectList, Failure> {
        Ok(ObjectList::read(mc, FAMILY, arguments)?)
    }
}

#[derive(clap::Args, Debug)]
pub(crate) struct ShowArguments {
    /// The command portal to show.
    #[arg(
        value_name = "OBJECT",
        value_parser = identity::of(FAMILY),
        help = "The command portal to show, written dpmcp.N"
    )]
    object: Identity,
}

impl Show for Objects {
    type Arguments = ShowArguments;
    type Report = PoolObject;

    fn show<M: McControl, K: KernelControl>(
        mc: &M,
        _kernel: &K,
        arguments: &ShowArguments,
        root: &str,
        config: &Path,
    ) -> Result<PoolObject, Failure> {
        PoolObject::read(mc, arguments.object, root, config)
    }
}
