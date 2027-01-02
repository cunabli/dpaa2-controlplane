//! `dpaa2ctl object dpcon`: the concentrators of the board (nested-cli task 5.1;
//! nested-cli task 5.4), and the verbs that create, destroy and set them
//! (object-mutations task 3.1).

use std::path::Path;

use dpaa2_api::contract::{KernelControl, McControl, WireRead};
use dpaa2_api::core::family::Family;
use dpaa2_api::core::model::DprcId;
use dpaa2_api::core::types::ConstructName;
use dpaa2_api::families::dpio::Priorities;
use dpaa2_api::families::pool_lifecycle::dpcon_default_priorities;
use dpaa2_tools::orchestration::mutation::families::pool::Concentrators;
use dpaa2_tools::orchestration::mutation::{LeafCreateOperands, plug_by_default};
use dpaa2_tools::orchestration::run::Run;

use super::super::identity::{self, Identity};
use super::super::pool::{PoolObject, priorities};
use super::super::verbs::{
    Create, List, ListArguments, ObjectList, ReadBack, Show, lifecycle_verbs, object_arguments,
    ranged,
};
use crate::error::report::Failure;

/// The family this module reads.
pub(crate) const FAMILY: Family = Family::Dpcon;

/// The verbs of the family.
pub(crate) struct Objects;

impl List for Objects {
    type Arguments = ListArguments;
    type Report = ObjectList;

    fn list<M: McControl>(mc: &M, arguments: &ListArguments) -> Result<ObjectList, Failure> {
        Ok(ObjectList::read(mc, FAMILY, arguments)?)
    }
}

object_arguments!();

lifecycle_verbs!(Concentrators);

crate::report::report! {
    /// One concentrator: what every pool object reports, then its priority count, which no
    /// backend reads back, so it is always `unknown`.
    #[derive(PartialEq)]
    show Concentrator("dpcon", 1) extends PoolObject {
        num_priorities: Option<u16>,
    }
}

impl Concentrator {
    /// The concentrator `id`, read as [`PoolObject::read`] reads it.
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
            num_priorities: None,
        })
    }
}

impl Show for Objects {
    type Arguments = ObjectArguments;
    type Report = Concentrator;

    fn show<M: McControl, K: KernelControl>(
        run: &Run<M, K>,
        arguments: &ObjectArguments,
        root: &str,
        config: &Path,
    ) -> Result<Concentrator, Failure> {
        let mc = run.mc();
        Concentrator::read(mc, arguments.object, root, config)
    }
}

impl ReadBack for Objects {
    const FAMILY: Family = FAMILY;
    type Report = Concentrator;

    fn read_back<M: McControl + WireRead, K: KernelControl>(
        run: &Run<M, K>,
        object: Identity,
        root: &str,
        config: &Path,
    ) -> Result<Option<Concentrator>, Failure> {
        let mc = run.mc();
        Concentrator::read(mc, object, root, config).map(Some)
    }
}

/// The catalogue path of `create`, which holds why a priority count is refused.
const CREATE_PATH: &str = "object dpcon create";

// The arguments of `create`: the label of the concentrator, where it goes, and its priority
// count, defaulting to the library's, and whether to plug it (ADR-0030).
#[derive(clap::Args, Debug)]
pub(crate) struct CreateArguments {
    #[arg(long)]
    label: ConstructName,
    #[arg(long, value_name = "CONTAINER", value_parser = identity::of(Family::Dprc))]
    container: Option<Identity>,
    #[arg(
        long,
        value_parser = ranged(CREATE_PATH, "num-priorities", priorities, u16::from(Priorities::MAX)),
        default_value_t = dpcon_default_priorities()
    )]
    num_priorities: Priorities,
    #[arg(long, action = clap::ArgAction::Set, default_value_t = plug_by_default(None))]
    plug: bool,
}

impl Create for Objects {
    type Arguments = CreateArguments;
    type Library = Concentrators;

    fn operands(arguments: &CreateArguments) -> Result<LeafCreateOperands<Priorities>, Failure> {
        Ok(LeafCreateOperands {
            container: arguments
                .container
                .map(|container| DprcId::new(container.object.ordinal())),
            label: arguments.label.clone(),
            configuration: arguments.num_priorities,
            plug: arguments.plug,
        })
    }
}
