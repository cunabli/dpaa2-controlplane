//! `dpaa2ctl object dpio`: the I/O portals of the board (nested-cli task 5.1;
//! nested-cli task 5.4), and the verbs that create, destroy and set them
//! (object-mutations task 3.1).

use std::path::Path;

use dpaa2_api::contract::{KernelControl, McControl, WireRead};
use dpaa2_api::core::family::Family;
use dpaa2_api::core::model::DprcId;
use dpaa2_api::core::types::ConstructName;
use dpaa2_api::families::dpio::default_dpio_cfg;
use dpaa2_api::families::dpio::{ChannelMode, DpioCfg, Priorities};
use dpaa2_tools::orchestration::mutation::families::pool::IoPortals;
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
pub(crate) const FAMILY: Family = Family::Dpio;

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

lifecycle_verbs!(IoPortals);

crate::report::report! {
    /// One I/O portal: what every pool object reports, then its create attributes, which no
    /// backend reads back, so they are always `unknown`.
    #[derive(PartialEq)]
    show IoPortal("dpio", 1) extends PoolObject {
        num_priorities: Option<u16>,
        channel_mode: Option<String>,
    }
}

impl IoPortal {
    /// The I/O portal `id`, read as [`PoolObject::read`] reads it.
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
            channel_mode: None,
        })
    }
}

impl Show for Objects {
    type Arguments = ObjectArguments;
    type Report = IoPortal;

    fn show<M: McControl, K: KernelControl>(
        run: &Run<M, K>,
        arguments: &ObjectArguments,
        root: &str,
        config: &Path,
    ) -> Result<IoPortal, Failure> {
        let mc = run.mc();
        IoPortal::read(mc, arguments.object, root, config)
    }
}

impl ReadBack for Objects {
    const FAMILY: Family = FAMILY;
    type Report = IoPortal;

    fn read_back<M: McControl + WireRead, K: KernelControl>(
        run: &Run<M, K>,
        object: Identity,
        root: &str,
        config: &Path,
    ) -> Result<Option<IoPortal>, Failure> {
        let mc = run.mc();
        IoPortal::read(mc, object, root, config).map(Some)
    }
}

/// The catalogue path of `create`, which holds why a priority count is refused.
const CREATE_PATH: &str = "object dpio create";

/// The channel mode `create` gives an I/O portal. A variant's doc is for the code; its help
/// lives in the help catalogue.
#[derive(clap::ValueEnum, Clone, Copy, Debug)]
pub(crate) enum ChannelModeChoice {
    /// A local dequeue channel.
    #[value(help = None)]
    LocalChannel,
    /// No local channel.
    #[value(help = None)]
    NoChannel,
}

impl From<ChannelMode> for ChannelModeChoice {
    fn from(mode: ChannelMode) -> Self {
        match mode {
            ChannelMode::LocalChannel => Self::LocalChannel,
            ChannelMode::NoChannel => Self::NoChannel,
        }
    }
}

// The arguments of `create`: the label of the I/O portal, where it goes, and its create
// attributes, each defaulting to the library's, and whether to plug it (ADR-0030).
#[derive(clap::Args, Debug)]
pub(crate) struct CreateArguments {
    #[arg(long)]
    label: ConstructName,
    #[arg(long, value_name = "CONTAINER", value_parser = identity::of(Family::Dprc))]
    container: Option<Identity>,
    #[arg(
        long,
        value_parser = ranged(CREATE_PATH, "num-priorities", priorities, u16::from(Priorities::MAX)),
        default_value_t = default_dpio_cfg().priorities
    )]
    num_priorities: Priorities,
    #[arg(long, value_enum, default_value_t = default_dpio_cfg().mode.into())]
    channel_mode: ChannelModeChoice,
    #[arg(long, action = clap::ArgAction::Set, default_value_t = plug_by_default(None))]
    plug: bool,
}

impl Create for Objects {
    type Arguments = CreateArguments;
    type Library = IoPortals;

    fn operands(arguments: &CreateArguments) -> Result<LeafCreateOperands<DpioCfg>, Failure> {
        Ok(LeafCreateOperands {
            container: arguments
                .container
                .map(|container| DprcId::new(container.object.ordinal())),
            label: arguments.label.clone(),
            configuration: DpioCfg {
                mode: match arguments.channel_mode {
                    ChannelModeChoice::LocalChannel => ChannelMode::LocalChannel,
                    ChannelModeChoice::NoChannel => ChannelMode::NoChannel,
                },
                priorities: arguments.num_priorities,
            },
            plug: arguments.plug,
        })
    }
}
