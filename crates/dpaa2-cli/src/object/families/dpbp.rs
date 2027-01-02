//! `dpaa2ctl object dpbp`: the buffer pools of the board (nested-cli task 5.1;
//! nested-cli task 5.4), and the verbs that create, destroy and set them
//! (object-mutations task 3.1).

use std::path::Path;

use dpaa2_api::contract::{KernelControl, McControl, WireRead};
use dpaa2_api::core::family::Family;
use dpaa2_api::core::model::DprcId;
use dpaa2_api::core::types::ConstructName;
use dpaa2_tools::orchestration::mutation::families::pool::BufferPools;
use dpaa2_tools::orchestration::mutation::{LeafCreateOperands, plug_by_default};
use dpaa2_tools::orchestration::run::Run;

use super::super::identity::{self, Identity};
use super::super::pool::PoolObject;
use super::super::verbs::{
    Create, List, ListArguments, ObjectList, ReadBack, Show, lifecycle_verbs, object_arguments,
};
use crate::error::report::Failure;

/// The family this module reads.
pub(crate) const FAMILY: Family = Family::Dpbp;

/// The verbs of the family.
pub(crate) struct Objects;

impl List for Objects {
    type Arguments = ListArguments;
    type Report = ObjectList;

    fn list<M: McControl>(mc: &M, arguments: &ListArguments) -> Result<ObjectList, Failure> {
        Ok(ObjectList::read(mc, FAMILY, arguments)?)
    }
}

crate::report::report! {
    /// One buffer pool: what every pool object reports.
    #[derive(PartialEq)]
    show BufferPool("dpbp", 1) extends PoolObject {}
}

impl BufferPool {
    /// The buffer pool `id`, read as [`PoolObject::read`] reads it.
    ///
    /// # Errors
    /// Propagates a backend read error, and refuses an object no container holds.
    fn read<M: McControl>(
        mc: &M,
        id: Identity,
        root: &str,
        config: &Path,
    ) -> Result<Self, Failure> {
        Ok(Self {
            base: PoolObject::read(mc, id, root, config)?,
        })
    }
}

object_arguments!();

lifecycle_verbs!(BufferPools);

impl Show for Objects {
    type Arguments = ObjectArguments;
    type Report = BufferPool;

    fn show<M: McControl, K: KernelControl>(
        run: &Run<M, K>,
        arguments: &ObjectArguments,
        root: &str,
        config: &Path,
    ) -> Result<BufferPool, Failure> {
        let mc = run.mc();
        BufferPool::read(mc, arguments.object, root, config)
    }
}

impl ReadBack for Objects {
    const FAMILY: Family = FAMILY;
    type Report = BufferPool;

    fn read_back<M: McControl + WireRead, K: KernelControl>(
        run: &Run<M, K>,
        object: Identity,
        root: &str,
        config: &Path,
    ) -> Result<Option<BufferPool>, Failure> {
        let mc = run.mc();
        BufferPool::read(mc, object, root, config).map(Some)
    }
}

// The arguments of `create`: the label of the buffer pool, where it goes, and whether to plug
// it (ADR-0030).
#[derive(clap::Args, Debug)]
pub(crate) struct CreateArguments {
    #[arg(long)]
    label: ConstructName,
    #[arg(long, value_name = "CONTAINER", value_parser = identity::of(Family::Dprc))]
    container: Option<Identity>,
    #[arg(long, action = clap::ArgAction::Set, default_value_t = plug_by_default(None))]
    plug: bool,
}

impl Create for Objects {
    type Arguments = CreateArguments;
    type Library = BufferPools;

    fn operands(arguments: &CreateArguments) -> Result<LeafCreateOperands<()>, Failure> {
        Ok(LeafCreateOperands {
            container: arguments
                .container
                .map(|container| DprcId::new(container.object.ordinal())),
            label: arguments.label.clone(),
            configuration: (),
            plug: arguments.plug,
        })
    }
}
